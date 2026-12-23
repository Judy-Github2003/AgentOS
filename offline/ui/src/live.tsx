import {invoke} from "@tauri-apps/api/core";
import {useEffect, useState} from "react";
import {Command, Settings2, Square, ArrowUpRight, Power} from "lucide-react";
import "./live.css";
type State = {ready:boolean, busy?:boolean, live?:boolean, provider?:string, mode?:string, key?:string};
const send = (action:string) => invoke<State>("live_center",{action});
export function LivePanel(){
 const [s,set]=useState<State>({ready:false});
 const [wait,busy]=useState(false), [error,fail]=useState("");
 useEffect(()=>{
    if(wait) return;
    let stale=false;
    const refresh=()=>send("status").then(v=>{if(!stale && typeof v?.ready==="boolean")set(v)}).catch(()=>{});
    refresh();
    const h=setInterval(refresh, s.ready?1100:5000);
    return ()=>{stale=true;clearInterval(h)};
 },[wait,s.ready]);
 async function control(action:string){
    busy(true);fail("");
    try{set(await send(action))}catch(e){fail(String(e))}finally{busy(false)}
 }
 return <section className="panel da-card live36" aria-label="实时助手">
   <div className="live36-top"><div className="live36-icon"><Command size={21}/></div>
    <div className="live36-title"><h2>实时助手</h2><div role="status">{s.ready?(s.live?"正在听取语音":s.busy?"正在执行": "已就绪"):"未启动"}</div></div>
    <div className="live36-buttons">
      {s.ready && <><button className="action" disabled={wait} onClick={()=>control("stop")}><Square size={14}/>停止任务</button><button className="action" disabled={wait} title="退出实时助手" aria-label="退出实时助手" onClick={()=>control("exit")}><Power size={16}/></button></>}
      <button className="action" disabled={wait} onClick={()=>control("settings")}><Settings2 size={16}/>模型设置</button>
      <button className="primary" disabled={wait} onClick={()=>control("panel")}>{wait?"请稍候…":s.ready?"显示指令栏":"打开指令栏"}<ArrowUpRight size={16}/></button>
    </div>
   </div>
   <p>{s.ready?<><b>{s.provider} · {s.mode}</b>　切回目标应用，按 <kbd>{s.key}</kbd> 输入指令。连按两次 Esc 停止。</>:"在任意应用上方输入指令。常用操作在本机处理，复杂任务可连接视觉模型。"}</p>
   {!s.ready && <small>开启云端视觉后，任务期间的屏幕和指令会发给所选模型。语音单独开启。</small>}
   {error && <p role="alert">{error}</p>}
 </section>;
}
