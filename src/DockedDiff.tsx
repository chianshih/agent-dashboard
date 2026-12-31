import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Repo } from "./GitPanel";
import { Review } from "./Review";

export function DockedDiff({path,session,close,reply}:{path:string;session:string;close:()=>void;reply:(message:string)=>void}){
 const [repo,setRepo]=useState<Repo|null>();
 const [error,fail]=useState("");
 const [revision,refresh]=useState(0);
 const storageKey="dockDiff:"+JSON.stringify([path,session]);
 const [item,pick]=useState(()=>localStorage.getItem(storageKey)??"");
 const [text,show]=useState("");
 useEffect(()=>{
   let live=true;
   fail("");
   invoke<Repo|null>("git_status",{path}).then(value=>{if(live)setRepo(value)}).catch(e=>{if(live)fail(String(e))});
   return ()=>{live=false}
 },[path,revision]);
 const items=(repo?.files??[]).flatMap(({file,index,work})=>[
  ...(work!==" "?[{file,staged:false}]:[]),
  ...(![" ","?"].includes(index)?[{file,staged:true}]:[])
 ]);
 const selected=items.find(entry=>JSON.stringify(entry)===item)??items[0];
 const key=JSON.stringify(selected);
 useEffect(()=>{
    let live=true;
    show("");
    if(!repo||!selected)return;
    localStorage.setItem(storageKey,key);
    fail("");
    invoke<string>("git_diff",{path:repo.root,...selected}).then(diff=>{if(live)show(diff||"No changes in this view.")}).catch(e=>{if(live)fail(String(e))});
    return ()=>{live=false}
 },[repo,key]);
 return <div className="embedded dockDiff">
   <div className="fileBar"><b>Diff</b><small title={path}>{repo?.branch??path}</small>
   <button onClick={()=>refresh(n=>n+1)}>Refresh</button><button onClick={close}>Close</button></div>
   {error&&<p role="alert">{error}</p>}
   {repo===null?<p>Git unavailable in this workspace.</p>:!repo?<p>Checking repository…</p>:!selected?<p>Working tree clean.</p>:<>
    <select aria-label="Diff file" value={key} onChange={e=>pick(e.target.value)}>{items.map(entry=><option key={JSON.stringify(entry)} value={JSON.stringify(entry)}>{entry.staged?"Staged":"Working"} · {entry.file}</option>)}</select>
    <div className="patch"><Review key={key} draftKey={storageKey+":"+key} text={text} file={selected.file} reply={reply}/></div>
   </>}
 </div>
}
