import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Source } from "./Files";
type Results = {
  matches:{path:string;line:number;excerpt:string}[];
  scanned:number;
  skipped:number;
  truncated:boolean;
};
export function FileSearch({source,go}:{source:Source;go:(path:string,line:number)=>void}){
  const [query,setQuery]=useState("");
  const [sensitive,matchCase]=useState(false);
  const [result,show]=useState<Results>();
  const [error,fail]=useState("");
  const [busy,wait]=useState(false);
  async function run(){
    if(busy||!query.trim())return;
    wait(true);fail("");show(undefined);
    try {show(await invoke<Results>("files_search",{source,query,sensitive}));}
    catch(e){fail(String(e))}finally{wait(false)}
  }
  return <div className="searchProject">
    <input autoFocus type="search" aria-label="Search file contents" placeholder="Search all files" value={query} disabled={busy}
      onChange={e=>{setQuery(e.target.value);show(undefined)}} onKeyDown={e=>{if(e.key==="Enter"){e.preventDefault();void run()}}}/>
    <div className="fileBar">
      <button disabled={busy} aria-pressed={sensitive} title="Match case" onClick={()=>{matchCase(!sensitive);show(undefined)}}>Aa</button>
      <button disabled={busy||!query.trim()} onClick={run}>{busy?"Searching…":"Search"}</button>
    </div>
    {error&&<small role="alert">{error}</small>}
    {result&&<><small>{result.matches.length} lines · {result.scanned} files · {result.skipped} skipped {result.truncated&&" · Partial results"}</small>
      <div>{result.matches.map(hit=><button key={hit.path+":"+hit.line} onClick={()=>go(hit.path,hit.line)}>
        <b>{hit.path} · {hit.line}</b><br/>{hit.excerpt}
      </button>)}</div></>}
  </div>
}
