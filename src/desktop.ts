import {createPlatformAdapter,type ActionSpec} from "./index.js";
export function windowAdapter(native:boolean,allowed:readonly string[],dispatch:(action:string,input?:string)=>Promise<string>){
 type Commands=Record<string,ActionSpec<string|undefined,string>>;
 const rules=Object.create(null);
 for(const name of allowed)rules[name]={capability:name,validateInput:(s:unknown)=>s===undefined||typeof s==="string",validateOutput:(s:unknown)=>typeof s==="string"};
 return createPlatformAdapter<Commands,string>({runtime:native?"native":"web",capabilities:allowed,rules,
 transport:async(action,input)=>({ok:true,value:await dispatch(action,input)})});
}
export function formatDuration(seconds:number,days=false){
 if(!Number.isSafeInteger(seconds)||seconds<0)throw new RangeError("seconds");
 const h=Math.floor(seconds/3600);
 return (days&&h>=24?Math.floor(h/24)+"天 ":"")+[days?h%24:h,Math.floor(seconds/60)%60,seconds%60].map(n=>String(n).padStart(2,"0")).join(":")
}
export function parseDuration(s:string,maxSeconds=Number.MAX_SAFE_INTEGER){
 if(!/^\d{1,12}:[0-5]\d:[0-5]\d$/.test(s))throw new RangeError("hours:minutes:seconds");
 const [h=0,m=0,t=0]=s.split(":").map(Number); const value=h*3600+m*60+t;
 if(!Number.isSafeInteger(value)||value>maxSeconds)throw new RangeError("duration");
 return value;
}
export function scopedId(...parts:string[]){
 if(!parts.length||parts.some(v=>!v))throw new TypeError("missing scope");
 return parts.map(encodeURIComponent).join("/");
}



export function bindTitleRegion(header:HTMLElement,invoke:(command:string)=>unknown){
 const handler=(e:MouseEvent)=>{
  if(e.button===0&&e.target instanceof Element&&!e.target.closest("button,nav,input,select,a,textarea,[data-no-drag]"))invoke(e.detail===2?"max":"drag")
 };
 header.addEventListener("mousedown",handler);
 return ()=>header.removeEventListener("mousedown",handler)
}
export function roleActions(role:string,roles:Readonly<Record<string,readonly string[]>>){
 return Object.hasOwn(roles,role)?Array.from(new Set(roles[role])):[]
}

export const captionActions=Object.freeze(["min","max","state","drag","close"] as const);
export function bindWindowCaption(header:HTMLElement,invoke:(cmd:string)=>Promise<string>,render:(maximized:boolean)=>void){
 let disposed=false,serial=0;
 const release=bindTitleRegion(header,invoke);
 const update=async()=>{const token=++serial;const value=await invoke("state");if(!disposed&&token===serial)render(value==="true")};
 render(false);window.addEventListener("resize",update);void update();
 return ()=>{disposed=true;release();window.removeEventListener("resize",update)}
}

/** Apply system changes immediately without writing a preference or a document revision. */
export function observeSystemColor(listener:(dark:boolean)=>void,source:Pick<MediaQueryList,"matches"|"addEventListener"|"removeEventListener">=window.matchMedia("(prefers-color-scheme: dark)")){
 const update=()=>listener(source.matches)
 source.addEventListener("change",update)
 update()
 return ()=>source.removeEventListener("change",update)
}
