/** Presets only. The host must enforce destination policy again at its transport boundary. */
export const assistantProviders = [
  {id:"deepseek-lan", endpoint:"", model:"", requiresKey:false, protocol:"chat"},
  {id:"deepseek", endpoint:"https://api.deepseek.com/chat/completions", model:"deepseek-flash", requiresKey:true, protocol:"chat"},
  {id:"openai", endpoint:"https://api.openai.com/v1/responses", model:"gpt-5-mini", requiresKey:true, protocol:"responses"},
  {id:"compatible", endpoint:"", model:"", requiresKey:false, protocol:"chat"}
] as const;
export type AssistantProvider = typeof assistantProviders[number]["id"];

export function assistantEndpoint(provider:AssistantProvider, address:string):string {
  const preset=assistantProviders.find(p=>p.id===provider);
  if(!preset)throw Error("provider");
  if(preset.endpoint){
    if(address.trim() && address.trim()!==preset.endpoint)throw Error("endpoint");
    return preset.endpoint;
  }
  const url=new URL(address.trim());
  const host=url.hostname, loopback=["127.0.0.1","[::1]","localhost"].includes(host);
  const lan=/^(?:10\.|192\.168\.|172\.(?:1[6-9]|2\d|3[01])\.)/.test(host)&&/^\d+\.\d+\.\d+\.\d+$/.test(host);
  if(url.username||url.password||url.hash||url.search||!["https:","http:"].includes(url.protocol))throw Error("endpoint");
  if(provider==="deepseek-lan"?!lan&&!loopback:url.protocol!=="https:"&&!loopback)throw Error("endpoint");
  let path=url.pathname.replace(/\/+$/,"");
  if(!path)path="/v1";
  if(!path.endsWith("/chat/completions"))path+="/chat/completions";
  url.pathname=path;
  return url.href;
}

/** Per-conversation ephemeral state. The application supplies its own authorized transport. */
export type AssistantMessage = Readonly<{role:"user"|"assistant"; text:string}>;
export interface AssistantConnection { provider?:AssistantProvider; endpoint:string; model:string; credential:string; include:boolean }
export interface AssistantRequest {
  readonly question:string;
  readonly history:readonly AssistantMessage[];
  readonly context?:string;
  readonly signal:AbortSignal;
}
export interface AssistantAdapter {
  local:(request:AssistantRequest)=>string|Promise<string>;
  remote?:(request:AssistantRequest, connection:Readonly<Omit<AssistantConnection,"include">>)=>Promise<string>;
  context?:()=>string;
}
export interface AssistantSnapshot {
  readonly messages:readonly AssistantMessage[];
  readonly busy:boolean;
  readonly error?:"endpoint"|"credential"|"model"|"unavailable"|"failed";
}
export function createAssistantSession(adapter:AssistantAdapter) {
  let snapshot:AssistantSnapshot={messages:[],busy:false};
  let controller:AbortController|undefined;
  let historyTarget="", historyStart=0, previousKey="", sentContext=false;
  const listeners=new Set<()=>void>();
  function publish(next:AssistantSnapshot) {snapshot=next;listeners.forEach(f=>f())}
  function cancel(){
    controller?.abort(); controller=undefined;
    if(snapshot.busy) publish({messages:snapshot.messages,busy:false});
  }
  function clear(){cancel();previousKey="";sentContext=false;historyTarget="";historyStart=0;publish({messages:[],busy:false})}
  async function send(value:string, connection?:Readonly<AssistantConnection>){
    const question=value.trim();
    if(!question||snapshot.busy) return false;
    const provider=connection?.provider, model=connection?.model.trim();
    let endpoint=connection?.endpoint.trim();
    if(provider){
      try{endpoint=assistantEndpoint(provider,endpoint||"")}
      catch{publish({...snapshot,error:"endpoint"});return false}
      if(assistantProviders.find(p=>p.id===provider)?.requiresKey&&!connection?.credential.trim()){
        publish({...snapshot,error:"credential"});return false;
      }
    }
    if(endpoint&&(!adapter.remote||!model)){
      publish({...snapshot,error:model?"unavailable":"model"});return false;
    }
    const flight=controller=new AbortController();
    // A newly selected provider must not receive prior local or other-provider conversation.
    const target=endpoint?JSON.stringify([provider,endpoint,model]):"";
    const nextKey=endpoint?connection?.credential.trim()||"":"";
    if(target!==historyTarget||previousKey!==nextKey||(sentContext&&!connection?.include)){historyTarget=target;historyStart=snapshot.messages.length}
    previousKey=nextKey;sentContext=!!endpoint&&!!connection?.include;
    const history=snapshot.messages.slice(historyStart).slice(-20).map(m=>({...m,text:m.text.slice(0,8000)}));
    historyStart=Math.max(0,historyStart-Math.max(0,snapshot.messages.length-98));
    const messages:AssistantMessage[]=[...snapshot.messages.slice(-98),{role:"user",text:question}];
    publish({messages,busy:true});
    try{
      const request:AssistantRequest={question,history,signal:flight.signal};
      const text=endpoint && model && connection && adapter.remote
        ? await adapter.remote({...request,...(connection.include&&adapter.context?{context:adapter.context()}: {})},
            {...(provider?{provider}:{}),endpoint,model,credential:nextKey})
        : await adapter.local(request);
      if(flight!==controller)return false;
      if(typeof text!=="string"||!text.trim()) throw Error("Empty reply");
      controller=undefined;
      publish({messages:[...messages,{role:"assistant",text}],busy:false});return true;
    }catch{
      if(flight===controller){controller=undefined;publish({messages,busy:false,error:"failed"})}
      return false;
    }
  }
  return {send,cancel,clear,getSnapshot:()=>snapshot,subscribe(fn:()=>void){listeners.add(fn);return ()=>{listeners.delete(fn)}}};
}

/** Work-area and requested dimensions are logical pixels, independent of DPI. */
export function fitWindow(available:{width:number;height:number}, preferred:{width:number;height:number}, minimum={width:420,height:300}){
  const bound=(n:number)=>Number.isFinite(n)&&n>0?Math.max(1,Math.floor(n)):1;
  const w=bound(available.width*.96),h=bound(available.height*.94);
  const minWidth=Math.min(bound(minimum.width),w),minHeight=Math.min(bound(minimum.height),h);
  return {width:Math.min(w,Math.max(minWidth,bound(preferred.width))),
    height:Math.min(h,Math.max(minHeight,bound(preferred.height))),minWidth,minHeight};
}
