# Desktop adapter recipe

~~~ts
import {roleActions,windowAdapter,bindTitleRegion} from "@ait/ait-sdk";
export function attach(header:HTMLElement, role:string, invoke:(cmd:string,input?:string)=>Promise<string>){
 const rules={editor:["state","min","max","drag","close"],dialog:["close"]};
 const api=windowAdapter(true,roleActions(role,rules),invoke);
 return api.supports("drag")?bindTitleRegion(header,k=>api.invoke(k,undefined)):()=>{};
}
~~~

Select the role in trusted host code and recheck it there. Use distinct grants per window. Never treat the frontend capability list as authority. For independent preferences use scopedId(product,role,user). Duration values are integer seconds. parseDuration accepts total hours, with two digits each for minutes and seconds.

For a frameless tool with all captionActions granted, use bindWindowCaption(header,invoke,render). Call its returned disposer on unmount. Native applications must repeat the per-window allowlist in the host.

Use observeSystemColor(dark => renderAppearance(dark)) once per window. It reports the initial OS choice synchronously and returns an unsubscribe function. Store explicit overrides per user and window role, outside shared documents.

## Optional assistant
Create one `createAssistantSession({local,remote,context})` per conversation. Pass getSnapshot and
subscribe to the renderer. Call send(question) for local use. A remote request needs an explicit
connection with endpoint and model. The host validates the destination and decides what may leave the device.
The context callback is only invoked on opt-in. Never put secrets in replies. Cancel drops late replies.
Use clear on close. Use fitWindow with the monitor work area converted to logical pixels before opening a window.
