import { test } from "node:test";
import assert from "node:assert/strict";
import { createPlatformAdapter } from "../dist/index.js";

const expectError = (code) => ({ ok: false, error: { code } });

const rules = {
  activity: {
    capability: "observe",
    validateInput: (value) => value === undefined,
    validateOutput: (value) => Number.isSafeInteger(value?.active) && value.active >= 0,
  },
  choose: {
    capability: "native-picker",
    validateInput: (value) => typeof value?.temporary === "boolean",
    validateOutput: (value) => typeof value === "string" || value === null,
  },
};

function setup(transport, tweaks = {}) {
  return createPlatformAdapter({
    runtime: "web",
    capabilities: ["observe"],
    rules,
    transport,
    ...tweaks,
  });
}

test("calls only a registered action and validates the response", async () => {
  const calls = [];
  const adapter = setup(async (action, input, options) => {
    calls.push([action, input, options.signal]);
    return { ok: true, value: { active: 0 } };
  });
  assert.equal(adapter.runtime, "web");
  assert.equal(adapter.supports("observe"), true);
  assert.equal(adapter.supports("native-picker"), false);
  assert.deepEqual(await adapter.invoke("activity", undefined), {
    ok: true, value: { active: 0 },
  });
  assert.deepEqual(calls, [["activity", undefined, undefined]]);
});

test("denies inherited keys, missing abilities and invalid inputs before dispatch", async () => {
  let count = 0;
  const adapter = setup(async () => { count += 1; });
  const toDeny = ["constructor", "__proto__", "/arbitrary", "desktop_exit", null, ["activity"]];
  for (const action of toDeny) {
    assert.deepEqual(await adapter.invoke(action, undefined), expectError("unsupported"));
  }
  assert.deepEqual(await adapter.invoke("choose", { temporary: true }), expectError("forbidden"));
  assert.deepEqual(await adapter.invoke("activity", null), expectError("invalid"));
  assert.equal(count, 0);
});

test("snapshots caller-owned rules and capabilities", async () => {
  const capabilities = ["observe"];
  const mutableRules = Object.create({ inherited: rules.activity });
  mutableRules.activity = { ...rules.activity };
  const adapter = setup(async () => ({ ok: true, value: { active: 1 } }), {
    capabilities, rules: mutableRules,
  });
  capabilities.push("native-picker");
  mutableRules.activity.validateOutput = () => false;
  mutableRules.choose = rules.choose;
  assert.equal(adapter.supports("native-picker"), false);
  assert.equal((await adapter.invoke("activity", undefined)).ok, true);
  assert.deepEqual(await adapter.invoke("inherited", undefined), expectError("unsupported"));
  assert.deepEqual(await adapter.invoke("choose", {}), expectError("unsupported"));
});

test("rejects malformed transport responses and keeps raw failures private", async () => {
  const bogus = [null, {}, { ok: 1 }, { ok: true, value: { active: -1 } }, {
    ok: false, code: "secret-provider-message",
  }];
  for (const reply of bogus) {
    assert.deepEqual(await setup(async () => reply).invoke("activity", undefined), expectError("invalid"));
  }
  assert.deepEqual(await setup(async () => {
    throw new Error("secret-provider-message");
  }).invoke("activity", undefined), expectError("unavailable"));
  assert.deepEqual(await setup(async () => ({
    ok: false, code: "forbidden", message: "secret-provider-message",
  })).invoke("activity", undefined), expectError("forbidden"));
});

test("fails closed even when a product validator throws", async () => {
  const adapter = (where) => setup(async () => ({ ok: true, value: { active: 0 } }), {
    rules: {
      ...rules,
      activity: { ...rules.activity, [where]: () => { throw new Error("private"); } },
    },
  });
  for (const where of ["validateInput", "validateOutput"]) {
    assert.deepEqual(await adapter(where).invoke("activity", undefined), expectError("invalid"));
  }
});

test("does not call a pre-cancelled transport and returns from an in-flight cancel", async () => {
  let calls = 0;
  let passedSignal;
  const adapter = setup(async (_action, _input, { signal }) => {
    calls += 1;
    passedSignal = signal;
    return new Promise(() => {});
  });
  const first = new AbortController();
  first.abort();
  assert.deepEqual(await adapter.invoke("activity", undefined, first), expectError("cancelled"));
  assert.equal(calls, 0);
  const second = new AbortController();
  const result = adapter.invoke("activity", undefined, second);
  second.abort();
  assert.deepEqual(await result, expectError("cancelled"));
  assert.equal(calls, 1);
  assert.equal(passedSignal, second.signal);
});

test("duration and scoped native actions", async()=>{
 const d=await import("../dist/index.js");
 for(const n of [0,86399,86400,3600000,4445767,36000000,99999999999])assert.equal(d.parseDuration(d.formatDuration(n)),n);
 assert.equal(d.formatDuration(4445767,true),"51天 10:56:07");
 assert.throws(()=>d.parseDuration("100:60:00"));
 const a=d.windowAdapter(true,["close"],async()=>"ok");
 assert.equal((await a.invoke("close")).ok,true);
 assert.equal((await a.invoke("state")).ok,false);
 assert.notEqual(d.scopedId("a/b","c"),d.scopedId("a","b/c"));
});

test("system color emits initial state and releases the listener", async()=>{
 const {observeSystemColor}=await import("../dist/index.js")
 const source=new EventTarget(),events=[]
 source.matches=false
 const stop=observeSystemColor(v=>events.push(v),source)
 source.matches=true;source.dispatchEvent(new Event("change"));stop()
 source.matches=false;source.dispatchEvent(new Event("change"))
 assert.deepEqual(events,[false,true])
})

import {createAssistantSession,fitWindow} from "../dist/index.js";
test("assistant disclosure, isolation and late response",async()=>{
 let payload, reads=0, resolve;
 const a=createAssistantSession({local:r=>r.question,context:()=>{reads++;return "summary"},remote:async r=>{payload=r;return "ok"}});
 const conn={endpoint:"https://example.invalid",model:"m",credential:"secret",include:false};
 await a.send("local");await a.send("external",conn);
 assert.equal(reads,0);assert.equal(payload.history.length,0);assert.equal(payload.context,undefined);
 await a.send("opt-in",{...conn,include:true});assert.equal(payload.history.length,2);assert.equal(payload.context,"summary");assert.equal(reads,1);
 assert.ok(!JSON.stringify(a.getSnapshot()).includes("secret"));
 const b=createAssistantSession({local:()=>new Promise(r=>resolve=r)});
 const task=b.send("waiting");b.clear();resolve("late");await task;assert.equal(b.getSnapshot().messages.length,0);
 assert.equal(a.getSnapshot().messages.length,6);
});
test("limit window and minimum to work area",()=>{
 for(const [width,height] of [[360,240],[980,600],[1920,1080]]){
 const r=fitWindow({width,height},{width:1500,height:850});
 assert.ok(r.minWidth<=r.width&&r.width<=width&&r.minHeight<=r.height&&r.height<=height);
 }
});
import {assistantEndpoint,assistantProviders} from "../dist/index.js";
test("presets pin cloud addresses, allow LAN inference and scope conversation history",async()=>{
 const cloud=assistantProviders.find(x=>x.id==="openai");
 assert.equal(assistantEndpoint("openai",""),"https://api.openai.com/v1/responses");
 assert.equal(assistantEndpoint("deepseek",""),"https://api.deepseek.com/chat/completions");
 assert.equal(assistantEndpoint("deepseek-lan","http://192.168.1.2:8000/v1/"),"http://192.168.1.2:8000/v1/chat/completions");
 assert.throws(()=>assistantEndpoint("openai","https://example.invalid"));
 for(const u of ["http://example.invalid","http://192.168.1.2.invalid","https://example.invalid","http://localhost/?k=x","http://169.254.1.1"])
   assert.throws(()=>assistantEndpoint("deepseek-lan",u));
 const calls=[];
 const a=createAssistantSession({local:()=>"local",context:()=> "read-only",remote:async(r,c)=>{calls.push([r,c]);return "reply"}});
 const config={provider:"openai",endpoint:cloud.endpoint,model:cloud.model,credential:"",include:true};
 assert.equal(await a.send("missing",config),false);assert.equal(calls.length,0);
 assert.equal(a.getSnapshot().error,"credential");
 await a.send("one",{...config,credential:"example-one"});
 await a.send("two",{...config,credential:"example-one",include:false});
 await a.send("three",{...config,credential:"example-two",include:false});
 assert.deepEqual(calls.map(([r])=>r.history.length),[0,0,0]);
 assert.equal(calls[0][0].context,"read-only");assert.equal(calls[1][0].context,undefined);
 assert.equal(calls[0][1].provider,"openai");
 assert.ok(!JSON.stringify(a.getSnapshot()).includes("example-one"));
 a.clear();assert.equal(a.getSnapshot().messages.length,0);
});