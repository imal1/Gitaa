
function resizeColumn(k,n){
 let value=Math.min(k==='graph'?160:220,Math.max(k==='hash'?76:k==='graph'?62:90,n))
 document.documentElement.style.setProperty('--'+k,Math.round(value)+'px')
}
function resize(k,n){
 const css=document.documentElement.style
 if(['author','date','hash','graph'].includes(k))return resizeColumn(k,n)
 css.setProperty('--'+k,k==='sidebar'?Math.max(175,Math.min(425,n))+'px':Math.max(15,Math.min(85,n))+'%')
}
function dimFor(k){
 const el=({sidebar:'#side',history:'#history',files:'#filePane',stage:'#staged',desc:'#desc'})[k]
 const node=el&&$(el),vertical=['history','stage','desc'].includes(k)
 return {start:node?(vertical?node.offsetHeight:node.offsetWidth):parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--'+k)),base:node&&k!=='sidebar'?(vertical?node.parentElement.clientHeight:node.parentElement.clientWidth):0,vertical}
}
document.addEventListener('pointerdown',e=>{
 if(!pop.hidden&&!pop.contains(e.target))hidePop()
 if(openSide&&!e.target.closest('#side,[data-act=toggleSidebar],#pop,dialog')){openSide=false;$('#side')?.classList.remove('mobileOpen')}
 const el=e.target.closest('[data-split]')
 if(!el||e.button!==0)return
 const k=el.dataset.split,d=dimFor(k)
 drag={el,k,...d,x:e.clientX,y:e.clientY};el.classList.add('dragged')
 el.setPointerCapture(e.pointerId);e.preventDefault()
})
document.addEventListener('pointermove',e=>{
 if(!drag)return
 let {k,start,x,y,base,vertical}=drag
 let delta=vertical?e.clientY-y:e.clientX-x
 if(k==='message'||k==='date')delta=-delta
 let key=k==='message'?'author':k==='date'?'hash':k
 let value=(k==='message'||k==='date'?drag.colStart??(drag.colStart=dimFor(key).start):start)+delta
 resize(key,base?value/base*100:value)
})
function stopDrag(){drag?.el.classList.remove('dragged');drag=null}
document.addEventListener('pointerup',stopDrag)
document.addEventListener('pointercancel',stopDrag)
document.addEventListener('dblclick',e=>{
 const splitter=e.target.closest('[data-split]')
 if(splitter){let k=splitter.dataset.split;document.documentElement.style.removeProperty('--'+(k==='message'?'author':k==='date'?'hash':k));return}
 if(e.target.id==='titlebar')document.body.classList.toggle('max')
})
function updateLog(){
 if(!$('#log'))return
 const matches=rows()
 if(matches.length&&!matches.some(c=>c.id===r.rev)){r.rev=matches[0].id;pick('rev',0)}
 r.second='';work=false
 $('#log').innerHTML=logHTML();$('#log').scrollTop=0
 if(!matches.length&&(query||focusPath))$('#lower').innerHTML=blank('search','调整筛选条件以查看详情')
 else $('#lower').innerHTML=lower()
}
function changePref(key,val){
 if(key==='stage')prefs.stage=val
 else prefs[key]=val
 marked=[];paint()
}
function runAction(key,at,e={}){
 const pos=key.indexOf(':'),a=pos<0?key:key.slice(0,pos),v=pos<0?'':key.slice(pos+1),j=Number(v)
 const inside=at?.closest?.('#pop')
 if(inside){at=null;hidePop()}
 if(!inside&&!sheet.open&&!['ref','file','rev'].includes(a))navTarget=null
 if(showMenu(key,at))return
 if(bookAction(a,v,at))return
 switch(a){
 case 'dismiss':dismiss();break
 case 'accept':accept();break
 case 'helpAct':dismiss();runAction(v);break
 case 'closeWin':case 'quit':case 'hide':case 'minimize':case 'min':$('#app').hidden=true;$('#restore').hidden=false;$('#restore').focus();break
 case 'restore':$('#app').hidden=false;$('#restore').hidden=true;break
 case 'max':case 'fullscreen':document.body.classList.toggle('max');break
 case 'theme':changePref('look',({system:'跟随系统',light:'浅色',dark:'深色'})[v]);break
 case 'glass':changePref('material',v);break
 case 'togglePref':changePref(v,!prefs[v]);break
 case 'tree':case 'flat':changePref('tree',a==='tree');break
 case 'mode':changePref('stage',v);break
 case 'byStatus':case 'byName':folderSort=a==='byName';paint();break
 case 'resetColumns':['graph','author','date','hash'].forEach(k=>document.documentElement.style.removeProperty('--'+k));dismiss();break
 case 'toggleSidebar':if(innerWidth<=840){openSide=!openSide;hiddenSide=false}else hiddenSide=!hiddenSide;paint();break
 case 'fold':collapsed.has(v)?collapsed.delete(v):collapsed.add(v);paint();break
 case 'status':case 'history':case 'search':if(a==='search'){const q=query;setPage('search');query=q;$('#query').value=q;updateLog()}else setPage(a);break
 case 'resetPath':scope='所有分支';focusPath=query='';setPage('history');break
 case 'rev':navTarget={type:'commit'};selectRevision(v,e.metaKey||e.ctrlKey||e.shiftKey);break
 case 'ref':{let [type,n]=v.split(':');refAction(type,+n,false);break}
 case 'file':{let [g,n]=v.split(':');pick(g,+n);$('#lower').innerHTML=lower();break}
 case 'toggle':{let [g,n]=v.split(':');moveFile(g,+n);break}
 case 'stopCompare':r.second='';pick('rev',0);paint();break
 case 'work':work=true;r.second='';pick(r.pending.length?'pending':'staged',0);paint();break
 case 'expand':fullDiff=!fullDiff;paint();break
 case 'source':blaming=false;fullDiff=false;selectRevision(r.history[j%r.history.length]?.id);break
 case 'findFile':showFileSearch=!showFileSearch;fileQ='';paint();$('#fileQ')?.focus();break
 case 'refresh':r.last='刚刚';good('已刷新 '+(home?'仓库列表':r.name));break
 case 'cancelJob':if(busy){clearTimeout(busy.timer);busy=null;good('已取消操作')};break
 case 'msg':r.draft=rev(v)?.msg||'';paint();$('#draft')?.focus();break
 case 'clearMsg':r.draft='';paint();break
 case 'pickRef':sheet.querySelector('[name=value]').value=v;break
 case 'seqUp':case 'seqDown':{const row=at.closest('.sequence'),next=row.nextElementSibling,prev=row.previousElementSibling;if(a==='seqUp'&&prev)row.before(prev),prev.before(row);else if(a==='seqDown'&&next)next.after(row);break}
 case 'upload':$('#avatarFile').dataset.who=v;$('#avatarFile').click();break
 case 'cut':case 'paste':case 'undo':case 'redo':case 'selectAll':case 'copy':{
 if(a==='copy'&&!document.getSelection().toString())copyText(marked.length?marked.map(i=>selectedFile()?.lines[i]).join('\n'):working()?selectedFile()?.path||r.path:r.rev)
 else{const el=$('#draft')||$('#query')||$('#folderQ');el?.focus()
 if(a==='paste'&&el&&clip){el.setRangeText(clip,el.selectionStart,el.selectionEnd,'end');el.dispatchEvent(new Event('input',{bubbles:true}))}
 else if(!document.execCommand(a))toast('请在文本框内使用系统快捷键','info')}
 break}
 default:operate(a,v,at)
 }
}
let lastClick={key:'',time:0}
document.addEventListener('click',e=>{
 if(e.target===sheet){let q=sheet.getBoundingClientRect();if(e.clientX<q.left||e.clientX>q.right||e.clientY<q.top||e.clientY>q.bottom)dismiss();return}
 const el=e.target.closest('[data-act]')
 if(el&&!el.disabled){
 const key=el.dataset.act,time=performance.now(),double=lastClick.key===key&&time-lastClick.time<380
 lastClick={key,time}
 if(double&&key.startsWith('file:')){if(working()&&prefs.dbl!=='在编辑器中打开')moveFile(group,choice);else operate('openFile');return}
 if(double&&key.startsWith('ref:branches:')){operate('checkoutNow');return}
 if(double&&key.startsWith('rev:')){operate('commitInfo');return}
 runAction(key,el,e)
 if(e.detail===0&&!sheet.open&&pop.hidden&&!el.isConnected)$$('[data-act]').find(x=>x.dataset.act===key)?.focus({preventScroll:true})
 return
 }
 const line=e.target.closest('[data-line]')
 if(line){
 const j=+line.dataset.line
 if(e.shiftKey&&marked.length){const i=marked[0];marked=Array.from({length:Math.abs(j-i)+1},(_,n)=>Math.min(i,j)+n)}
 else if(e.metaKey||e.ctrlKey)marked=marked.includes(j)?marked.filter(x=>x!==j):marked.concat(j)
 else marked=marked.length===1&&marked[0]===j?[]:[j]
 $$('[data-line]').forEach(el=>el.classList.toggle('marked',marked.includes(+el.dataset.line)))
 const control=$('.hunk button')
 if(control){control.dataset.act=marked.length?'applyLines':'applyHunk';control.textContent=marked.length?'处理所选行':working()?group==='staged'?'取消暂存块':'暂存块':'反向应用块'}
 }
})
document.addEventListener('contextmenu',e=>{
 if(sheet.open||e.target.closest('input,textarea'))return
 let el=e.target.closest('[data-tab],[data-book],[data-act^="ref:"],[data-act^="rev:"],[data-act^="file:"],[data-line],.loghead,.workrow')
 if(!el)return
 const at=[e.clientX,e.clientY];e.preventDefault()
 let [a,t,j]=el.dataset.act?.split(':')||[]
 if(el.dataset.tab!=null){navTarget={j:+el.dataset.tab};if(tabs[navTarget.j])showMenu('tabMenu',at);else showMenu('tabs',at)}
 else if(el.dataset.book!=null){navTarget={j:+el.dataset.book};if(home==='home')showMenu('bookMenu',at);else menu([['复制地址','url:'+navTarget.j],['克隆…','cloneBook:'+navTarget.j]],at)}
 else if(a==='ref')refAction(t,+j,true,at)
 else if(a==='rev'){navTarget={type:'commit'};if(t!==r.rev||work)selectRevision(t);showMenu('revMenu',at)}
 else if(a==='file'){pick(t,+j);paint();showMenu('fileMenu',at)}
 else if(el.dataset.line!=null){let n=+el.dataset.line;if(!marked.includes(n)){marked=[n];$$('[data-line]').forEach(x=>x.classList.toggle('marked',x===el))}showMenu('lineMenu',at)}
 else if(a==='work')menu([['文件状态','status'],['准备提交','prepareCommit'],['贮藏…','stash']],at)
 else menu([['调整列宽…','columnSettings'],['恢复默认列宽','resetColumns']],at)
})
document.addEventListener('input',e=>{
 const el=e.target
 switch(el.id){
 case 'draft':r.draft=el.value;break
 case 'query':query=el.value;updateLog();break
 case 'navQ':{navQ=el.value;let temp=document.createElement('div');temp.innerHTML=sidebar();$('#navlist').innerHTML=temp.firstElementChild.innerHTML;break}
 case 'folderQ':folderQ=el.value;$('#bookList').innerHTML=bookList();break
 case 'fileQ':fileQ=el.value;paint();break
 }
})
document.addEventListener('change',e=>{
 const el=e.target,key=el.dataset.set,value=el.type==='checkbox'?el.checked:el.value
 if(el.id==='avatarFile'&&el.files.length){
 let url=URL.createObjectURL(el.files[0]),id=el.dataset.who
 if(avImages[id])URL.revokeObjectURL(avImages[id]);avImages[id]=url;el.value='';dismiss();paint();return
 }
 if(el.name==='ref'&&$('#pickDetail'))$('#pickDetail').innerHTML=pickerInfo(value)
 if(!key)return
 switch(key){
 case 'activeFolder':activeFolder=value;break
 case 'account':remoteAccount=el.selectedIndex;break
 case 'scope':scope=value;activeNav='';break
 case 'order':order=value;break
 case 'remote':prefs.remote=value;break
 case 'searchKind':searchKind=value;break
 case 'fileFilter':fileFilter=value;break
 case 'pushAfter':r.pushAfter=value;return
 }
 if(['scope','order','searchKind'].includes(key)){updateLog();return}
 paint()
})
const shortcuts=Object.fromEntries(Object.values(catalog).flat().filter(x=>x&&x[2]).map(x=>[x[2],x[1]]))
sheet.addEventListener('cancel',e=>{e.preventDefault();dismiss()})
document.addEventListener('keydown',e=>{
 if(e.isComposing)return
 let el=e.target,k=e.key
 if(!pop.hidden){
 if(k==='Escape'){hidePop();popOrigin?.focus?.();e.preventDefault();return}
 if(k==='ArrowDown'||k==='ArrowUp'){let opts=$$('#pop button:enabled');opts[(opts.indexOf(el)+(k==='ArrowDown'?1:-1)+opts.length)%opts.length]?.focus();e.preventDefault();return}
 }
 if(sheet.open){if(k==='Enter'&&!el.matches('button,textarea,select,summary')&&!sheet.querySelector('.danger')){e.preventDefault();accept()}return}
 if(el.dataset.split&&k.startsWith('Arrow')){
 const key=el.dataset.split,d=dimFor(key),n=d.start+(['ArrowLeft','ArrowUp'].includes(k)?-12:12)
 resize(key,d.base?n/d.base*100:n);e.preventDefault();return
 }
 if(k==='Escape'){
 if(fullDiff){fullDiff=false;blaming=false;paint()}
 else if(openSide){openSide=false;paint()}
 else if(r.second){r.second='';paint()}
 else if(query||focusPath){query=focusPath='';paint()}
 else if(marked.length){marked=[];paint()}
 return
 }
 if(k==='Enter'&&home&&$('#browser .inputs')&&el.matches('input')){e.preventDefault();makeBook();return}
 if((k==='Enter'||k===' ')&&el.matches('[role=button]')){e.preventDefault();runAction(el.dataset.act,el,e);return}
 if((k==='ArrowDown'||k==='ArrowUp')&&el.matches('.logrow,.file')){
 const next=k==='ArrowDown'?el.nextElementSibling:el.previousElementSibling
 if(next?.dataset.act){e.preventDefault();let key=next.dataset.act;runAction(key,next,e);$$('[data-act]').find(x=>x.dataset.act===key)?.focus()}return
 }
 if(!(e.metaKey||e.ctrlKey))return
 if(el.matches('input,textarea')&&['a','x','v','c','z','y'].includes(k.toLowerCase()))return
 let char=k==='Enter'?'↩':k.toUpperCase()
 if(e.code.startsWith('Key'))char=e.code.slice(3)
 if(e.code==='BracketLeft')char='['
 if(e.code==='BracketRight')char=']'
 let id=shortcuts[(e.altKey?'⌥':e.shiftKey?'⇧':'')+'⌘'+char]
 if(e.altKey&&!id){let i=customs.findIndex(x=>x.shortcut.toUpperCase()===char);if(i>=0)id='run:'+i}
 if(id&&!disabled(id)){e.preventDefault();hidePop();runAction(id)}
})
let draggingFile=null
document.addEventListener('dragstart',e=>{
 const file=e.target.closest('.file[draggable=true]')
 if(file){draggingFile=file.dataset.act.split(':').slice(1);e.dataTransfer.setData('text/plain',file.title);e.dataTransfer.effectAllowed='move'}
})
document.addEventListener('dragover',e=>{
 if(!draggingFile&&!e.dataTransfer.types.includes('Files'))return
 e.preventDefault()
 let host=e.target.closest('[data-drop]')
 $$('[data-drop]').forEach(x=>x.classList.toggle('drop',x===host))
})
function clearDrag(){draggingFile=null;$$('.drop').forEach(x=>x.classList.remove('drop'))}
document.addEventListener('dragend',clearDrag)
document.addEventListener('drop',e=>{
 e.preventDefault()
 let host=e.target.closest('[data-drop]')
 if(draggingFile&&host&&host.dataset.drop!==draggingFile[0])moveFile(draggingFile[0],+draggingFile[1])
 else if(e.dataTransfer.files.length){
 const name=e.dataTransfer.files[0].name;goHome('add');$('#browser [name=name]').value=name;$('#browser [name=path]').value='/Users/demo/Projects/'+name
 }
 clearDrag()
})
window.addEventListener('resize',hidePop)
let lastAutoFetch=Date.now()
setInterval(()=>{if(!home&&!busy&&r.remote&&+prefs.fetch>0&&Date.now()-lastAutoFetch>=+prefs.fetch*60000){lastAutoFetch=Date.now();syncJob('fetch',r.remote)}},30000)

