export type Axis = "side" | "stack";
export type Tree = string | {axis:Axis; ratio:number; first:Tree; second:Tree};
export type Layouts = Record<string,Tree>;
export type Box={left:number;top:number;width:number;height:number};
export function owner(id:string){return id.replace(/^(files|diff):/,"")}
export function leaves(tree:Tree):string[]{
  return typeof tree==="string"?[tree]:[...leaves(tree.first),...leaves(tree.second)]
}
export function keep(tree:Tree,accept:(key:string)=>boolean):Tree|undefined{
  if(typeof tree==="string")return accept(tree)?tree:undefined;
  const first=keep(tree.first,accept),second=keep(tree.second,accept);
  return first&&second?{...tree,first,second}:first??second;
}
export function divide(tree:Tree,at:string,id:string,axis:Axis):Tree{
  if(id===at)return tree;
  if(typeof tree==="string")return tree===at?{first:at,second:id,axis,ratio:.5}:tree;
  // Choosing the same pair again rotates the divider without moving either PTY.
  if((tree.first===at&&tree.second===id)||(tree.second===at&&tree.first===id))return {...tree,axis};
  if(leaves(tree).includes(id))return tree;
  return {...tree,first:divide(tree.first,at,id,axis),second:divide(tree.second,at,id,axis)}
}
export function resize(tree:Tree,key:string,ratio:number):Tree{
  if(typeof tree==="string")return tree;
  if(JSON.stringify(leaves(tree.first))===key)return {...tree,ratio:Math.min(.85,Math.max(.15,ratio))};
  return {...tree,first:resize(tree.first,key,ratio),second:resize(tree.second,key,ratio)}
}
export function geometry(tree:Tree){
  const panes=new Map<string,Box>();
  const bars:{key:string;axis:Axis;box:Box;ratio:number}[]=[];
  function visit(node:Tree,box:Box){
    if(typeof node==="string"){panes.set(node,box);return}
    const {axis,ratio,first,second}=node;
    const span=axis==="side"?"width":"height",start=axis==="side"?"left":"top";
    bars.push({key:JSON.stringify(leaves(first)),axis,ratio,box});
    visit(first,{...box,[span]:box[span]*ratio});
    visit(second,{...box,[span]:box[span]*(1-ratio),[start]:box[start]+box[span]*ratio});
  }
  visit(tree,{left:0,top:0,width:100,height:100});
  return {panes,bars}
}
export function bounds(box?:Box){
  if(!box)return;
  return {position:"absolute" as const,left:box.left+"%",top:box.top+"%",width:box.width+"%",height:box.height+"%"};
}
export function restore(value:unknown):Layouts{
  const layouts:Layouts={};
  if(!value||typeof value!=="object")return layouts;
  for(const [path,raw] of Object.entries(value)){
    const seen=new Set<string>();
    function valid(t:any,depth=0):boolean{
      if(depth>32)return false;
      if(typeof t==="string"){
        if(!t||seen.has(t))return false;
        seen.add(t);return true;
      }
      return !!t&&["side","stack"].includes(t.axis)&&Number.isFinite(t.ratio)&&t.ratio>=.15&&t.ratio<=.85&&valid(t.first,depth+1)&&valid(t.second,depth+1);
    }
    if(path.startsWith("/")&&valid(raw)&&[...seen].some(k=>owner(k)===k))layouts[path]=raw;
  }
  return layouts;
}
