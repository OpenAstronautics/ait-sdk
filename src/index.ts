export type Runtime = "web" | "native";

export type ActionSpec<Input, Output> = {
  readonly input: Input;
  readonly output: Output;
};

type ActionMap<Actions> = {
  readonly [Name in keyof Actions]: ActionSpec<unknown, unknown>;
};

type ActionName<Actions> = Extract<keyof Actions, string>;

export type PlatformErrorCode =
  | "unsupported"
  | "forbidden"
  | "invalid"
  | "unavailable"
  | "cancelled";

export type PlatformResult<Output> =
  | { readonly ok: true; readonly value: Output }
  | { readonly ok: false; readonly error: { readonly code: PlatformErrorCode } };

export type TransportReply =
  | { readonly ok: true; readonly value: unknown }
  | { readonly ok: false; readonly code: PlatformErrorCode };

export interface ActionRequestOptions {
  readonly signal?: AbortSignal;
}

export type PlatformTransport<Actions extends ActionMap<Actions>> = <
  Name extends ActionName<Actions>,
>(
  action: Name,
  input: Actions[Name]["input"],
  options: ActionRequestOptions,
) => Promise<TransportReply>;

type ActionRule<Spec extends ActionSpec<unknown, unknown>, Capability> = {
  readonly capability?: Capability;
  readonly validateInput: (value: unknown) => value is Spec["input"];
  readonly validateOutput: (value: unknown) => value is Spec["output"];
};

type PlatformRules<Actions extends ActionMap<Actions>, Capability> = {
  readonly [Name in ActionName<Actions>]?: ActionRule<Actions[Name], Capability>;
};

export interface PlatformAdapterOptions<
  Actions extends ActionMap<Actions>,
  Capability extends string,
> {
  readonly runtime: Runtime;
  readonly capabilities: readonly Capability[];
  readonly rules: PlatformRules<Actions, Capability>;
  readonly transport: PlatformTransport<Actions>;
}

export interface PlatformAdapter<
  Actions extends ActionMap<Actions>,
  Capability extends string,
> {
  readonly runtime: Runtime;
  supports(capability: Capability): boolean;
  invoke<Name extends ActionName<Actions>>(
    action: Name,
    input: Actions[Name]["input"],
    options?: ActionRequestOptions,
  ): Promise<PlatformResult<Actions[Name]["output"]>>;
}

function failure(code: PlatformErrorCode): PlatformResult<never> {
  return { ok: false, error: { code } };
}

function knownFailure(code: unknown): code is PlatformErrorCode {
  return code === "unsupported" || code === "forbidden" || code === "invalid"
    || code === "unavailable" || code === "cancelled";
}

async function withCancellation(
  reply: Promise<TransportReply>,
  signal?: AbortSignal,
): Promise<TransportReply> {
  if (!signal) return reply;
  let cancel: () => void = () => {};
  try {
    return await new Promise<TransportReply>((resolve, reject) => {
      cancel = () => resolve({ ok: false, code: "cancelled" });
      signal.addEventListener("abort", cancel, { once: true });
      if (signal.aborted) cancel();
      void reply.then(resolve, reject);
    });
  } finally {
    signal.removeEventListener("abort", cancel);
  }
}

export function createPlatformAdapter<
  Actions extends ActionMap<Actions>,
  Capability extends string = string,
>(
  options: PlatformAdapterOptions<Actions, Capability>,
): PlatformAdapter<Actions, Capability> {
  const { runtime, transport } = options;
  const capabilities = new Set(options.capabilities);
  // Copy only enumerable own rules into a null-prototype table. Later changes
  // to the caller's rule objects do not change this adapter's authority.
  const rules = Object.create(null) as {
    -readonly [Name in ActionName<Actions>]?: ActionRule<Actions[Name], Capability>;
  };
  for (const action of Object.keys(options.rules) as ActionName<Actions>[]) {
    const rule = options.rules[action];
    if (rule) rules[action] = { ...rule };
  }

  async function invoke<Name extends ActionName<Actions>>(
    action: Name,
    input: Actions[Name]["input"],
    request: ActionRequestOptions = {},
  ): Promise<PlatformResult<Actions[Name]["output"]>> {
    if (typeof action !== "string") return failure("unsupported");
    const rule = rules[action];
    if (!rule) return failure("unsupported");
    if (rule.capability !== undefined && !capabilities.has(rule.capability)) {
      return failure("forbidden");
    }
    try {
      if (!rule.validateInput(input)) return failure("invalid");
    } catch {
      return failure("invalid");
    }

    const { signal } = request;
    if (signal?.aborted) return failure("cancelled");

    let reply: TransportReply;
    try {
      reply = await withCancellation(transport(action, input, { signal }), signal);
    } catch {
      return failure(signal?.aborted ? "cancelled" : "unavailable");
    }
    if (signal?.aborted) return failure("cancelled");
    if (!reply || typeof reply !== "object") return failure("invalid");
    try {
      if (reply.ok === false) {
        return failure(knownFailure(reply.code) ? reply.code : "invalid");
      }
      if (reply.ok === true && rule.validateOutput(reply.value)) {
        return { ok: true, value: reply.value };
      }
    } catch {
      return failure("invalid");
    }
    return failure("invalid");
  }

  return Object.freeze({
    runtime,
    supports: (capability: Capability) => capabilities.has(capability),
    invoke,
  });
}

export * from "./desktop.js";
