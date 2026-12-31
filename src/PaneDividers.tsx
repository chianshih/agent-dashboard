import {bounds,type geometry} from "./layout";
export function PaneDividers({bars,adjust}:{bars:ReturnType<typeof geometry>["bars"];adjust:(key:string,ratio:number)=>void}){
 return <>{bars.map(({key,axis,ratio,box})=>{
   const side=axis==="side";
   const p=side?"left":"top",size=side?"width":"height";
   return <div key={key} role="separator" tabIndex={0}
     aria-label={side?"Resize columns":"Resize rows"} aria-orientation={side?"vertical":"horizontal"}
     aria-valuenow={Math.round(100*ratio)} aria-valuemin={15} aria-valuemax={85}
     className={"paneBar "+axis}
     style={{...bounds(box),[p]:(box[p]+box[size]*ratio)+"%",[size]:"8px"}}
     onPointerDown={e=>{e.preventDefault();e.currentTarget.setPointerCapture(e.pointerId)}}
     onPointerMove={e=>{
       if(!e.currentTarget.hasPointerCapture(e.pointerId))return;
       const frame=e.currentTarget.parentElement!.getBoundingClientRect();
       const percent=100*((side?e.clientX:e.clientY)-frame[p])/frame[size];
       if(Number.isFinite(percent))adjust(key,(percent-box[p])/box[size]);
     }}
     onDoubleClick={()=>adjust(key,.5)}
     onKeyDown={e=>{
       const delta=e.key===(side?"ArrowLeft":"ArrowUp")?-.05:e.key===(side?"ArrowRight":"ArrowDown")?.05:0;
       if(delta){e.preventDefault();adjust(key,ratio+delta)}
     }}/>
 })}</>
}
