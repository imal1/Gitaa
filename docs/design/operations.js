
function typed(t){return document.createTextNode(t).textContent}
function copyText(t){
 clip=String(t||'')
 try{navigator.clipboard.writeText(clip).then(()=>toast('已复制'),()=>notice('复制内容',clip))}catch{notice('复制内容',clip)}
}
const hash=()=>Math.floor(Math.random()*0xfffffff).toString(16).padStart(7,'0')
function pick(g,j){choice=j;group=g;marked=[];blaming=false}
function setPage(p){
 r.page=p;resetView();paint(false)
 if(p==='search')$('#query')?.focus()
}
function selectRevision(id,multi=false){
 if(!r.history.some(c=>c.id===id)){toast('当前历史中没有该修订','info');return}
 if(r.page==='status')r.page='history'
 if(multi&&r.rev!==id)r.second=r.second===id?'':id
 else{r.rev=id;r.second=''}
 work=false;fullDiff=false;fileQ='';fileFilter='全部文件';pick('rev',0);paint()
 $(`[data-act="rev:${id}"]`)?.scrollIntoView({block:'nearest'})
}
function addTo(arr,f){
 const existing=arr.find(x=>x.path===f.path)
 if(existing){existing.lines=[...new Set([...existing.lines,...f.lines])];existing.status=f.status}
 else arr.push(clone(f))
}
function moveFile(g,j,all=false){
 if(!working())return
 if(r.conflicts.length&&r[g][j]?.status==='U')return operate('resolve')
 const dest=g==='pending'?'staged':'pending'
 const fs=all?r[g].splice(0):r[g].splice(j,1)
 for(let f of fs)if(f.status!=='U')addTo(r[dest],f);else r[g].push(f)
 pick(r[g].length?g:dest,r[g].length?Math.min(j,r[g].length-1):Math.max(0,r[dest].length-1));paint()
}
function applyLines(act,all=false){
 const f=selectedFile()
 if(!f||prefs.spaces||r.hg||f.binary)return toast('当前差异只支持整文件操作','info')
 let chosen=f.lines.map((s,i)=>s[0]!==' '&&(all||marked.includes(i))?i:-1).filter(i=>i!==-1)
 if(!chosen.length)return toast('先选择带有 + 或 − 的差异行','info')
 const change=()=>{
 let piece={...f,lines:f.lines.filter((s,i)=>s[0]===' '||chosen.includes(i))}
 if(act==='reverse'){
 piece.lines=piece.lines.map(s=>s.startsWith('+')?'-'+s.slice(1):s.startsWith('-')?'+'+s.slice(1):s);addTo(r.pending,piece)
 }else{
 if(act!=='lineDiscard')addTo(act==='lineStage'?r.staged:r.pending,piece)
 f.lines=f.lines.filter((s,i)=>!chosen.includes(i))
 if(!f.lines.some(s=>s[0]!==' '))r[group].splice(choice,1)
 pick(r[group].length?group:r.pending.length?'pending':'staged',0)
 }
 marked=[];good((act==='reverse'?'反向应用':act==='lineStage'?'暂存':act==='lineUnstage'?'取消暂存':'丢弃')+'了 '+chosen.length+' 行更改',f.path)
 }
 if(['reverse','lineDiscard'].includes(act))confirmIt(act==='reverse'?'反向应用更改？':'丢弃所选行？',`${f.path} · ${chosen.length} 行变更`,act==='reverse'?'反向应用':'丢弃',change)
 else change()
}
function pushRevision(msg,files,other={}){
 const c={id:hash(),msg,who:0,time:'刚刚',files:clone(files),lane:0,parents:r.history.length?[r.refs[r.branch]||r.history[0].id]:[],...other}
 r.history.unshift(c);r.rev=r.refs[r.branch]=c.id;r.ahead++;r.second='';return c
}
function commitChanges(){
 const msg=r.draft.trim()
 if(!msg){$('#draft')?.focus();return toast('请先填写提交说明','info')}
 if(r.conflicts.length)return operate('resolve')
 function finish(){
 const files=r.staged.splice(0),old=r.amend?r.history.shift():null
 if(old){r.ahead=Math.max(0,r.ahead-1);old.files.forEach(f=>{if(!files.some(g=>g.path===f.path))files.push(f)})}
 const lines=msg.split('\n')
 const c=pushRevision(lines[0],files,{note:lines.slice(1).join('\n'),signed:r.sign||prefs.sign,author:r.prefs.author})
 if(old)c.parents=old.parents
 r.draft='';r.amend=false;r.operation='';r.resolved=[];record('提交 '+c.id,msg)
 setPage('history');toast('已提交 '+c.id)
 if(r.pushAfter)syncJob('push',r.remote)
 }
 if(!r.staged.length&&!r.amend){if(!r.pending.length)return toast('暂无可提交的更改','info');return confirmIt('提交所有更改？','还没有选中文件。将暂存并提交全部 '+r.pending.length+' 个文件。','全部提交',()=>{r.staged=r.pending.splice(0);finish()},false)}
 finish()
}
function syncJob(a,remote,branch=r.branch){
 const target=r
 if(busy)return toast('请等待当前操作完成','info')
 const label=labels[a]||a
 busy={label:'正在'+label,timer:setTimeout(()=>{
 busy=null
 if(!remote||!target.url||target.url.includes('offline')){
 record(label+'失败','远程地址不可用',target);paint()
 return modal(label+'失败',note('远程地址不可用。本地提交已保留，请检查远程仓库设置。'),()=>{dismiss();switchRepo(target);operate('remotes')},'检查设置')
 }
 if(a==='push'){target.ahead=0;target.remoteHead=target.refs[branch]||target.rev}
 if(a==='pull'){target.behind=0;target.last='刚刚'}
 if(a==='fetch')target.last='刚刚'
 record(label+'完成',remote+'/'+branch,target);paint();toast(target.name+' · '+label+'完成')
 },800)}
 paint()
}
function refs(){return [...new Set([...Object.keys(r.refs),...Object.keys(r.tags),...(r.remote?[r.remote+'/'+r.branch]:[]),...r.history.map(c=>c.id)])]}
function resolveId(x){return r.refs[x]||r.tags[x]||(x===r.remote+'/'+r.branch?r.remoteHead:r.history.find(c=>c.id.startsWith(x))?.id)}
function checkout(branch,id){
 if(!branch)return
 r.branch=branch;r.rev=id||r.refs[branch]||r.rev;r.refs[branch]=r.rev
 setPage(r.bare?'history':'history');good('已检出 '+branch)
}
function refName(type,j){return ({branches:Object.keys(r.refs),tags:Object.keys(r.tags),remote:[r.remote,...Object.keys(r.refs).map(b=>r.remote+'/'+b)],stashes:r.stash.map(s=>s.name),modules:r.modules,trees:r.trees,bookmarks:r.bookmarks})[type]?.[j]||''}
function refAction(type,j,ctx,at){
 const name=refName(type,j)
 navTarget={type,j,name}
 if(ctx){const key={branches:'branchMenu',tags:'tagMenu',remote:j?'branchMenu':'remoteMenu',stashes:'stashMenu'}[type]
 if(key)return showMenu(key,at)
 return menu([['查看详情','refDetail'],['打开管理…',type==='modules'?'submodule':type==='trees'?'subtree':'hg']],at)}
 openSide=false
 if(type==='remote'&&!j){r.branchesOpen.remote=!r.branchesOpen.remote;paint();return}
 if(type==='stashes')return operate('inspectStash')
 if(type==='modules'||type==='trees')return advanced(type==='modules'?'submodule':'subtree')
 activeNav=type+':'+j;scope=name;query=focusPath='';r.page='history';work=fullDiff=false;pick('rev',0);r.rev=resolveId(name)||r.rev;r.second='';paint(false)
}
function startConflict(operation,branch){
 r.saved.prior={pending:clone(r.pending),staged:clone(r.staged)}
 r.operation=operation;r.mergeFrom=branch;r.conflicts=['src/ui/browser.rs'];r.resolved=[]
 const f=getfile(0);f.status='U';f.lines=[' <<<<<<< 当前分支','-    let keyword = query.to_lowercase();',' =======','+    let keyword = query.trim().to_lowercase();',' >>>>>>> '+branch];r.pending.unshift(f)
 setPage('status')
}
function applyTheme(d){Object.assign(prefs,d);paint()}
function operate(a,v='',at){
 const f=selectedFile(),c=rev(),target=navTarget?.name||'',j=navTarget?.j||0
 const label=labels[a]||'仓库操作'
 const branchSource=target||Object.keys(r.refs).find(b=>b!==r.branch)||r.rev
 const path=f?.path||r.path
 const guard=()=>toast('请先选择一个文件','info')
 const nameField=(t,val='')=>field('name',t+' *',val)
 const refField=(t='源分支或提交',value=target||r.rev)=>field('ref',t,value,refs())
 switch(a){
 case 'prepareCommit':setPage('status');$('#draft')?.focus();break
 case 'commit':commitChanges();break
 case 'commitOptions':modal('提交选项',field('author','作者',r.prefs.author||people[0])+field('email','邮箱',r.prefs.email||'zhoujun@example.org')+field('template','提交模板','不使用',['不使用','新功能','修复问题','添加测试','自定义'])+field('custom','自定义模板','','textarea')+tick('sign','对提交签名',r.sign??prefs.sign)+tick('signoff','添加 Signed-off-by',r.signoff)+tick('amend','修改上次提交',r.amend),d=>{r.prefs.author=d.author;r.prefs.email=d.email;r.sign=d.sign;r.signoff=d.signoff;r.amend=d.amend
 if(d.amend&&!r.draft)r.draft=r.history[0]?.msg||''
 let prefix={'新功能':'feat: ','修复问题':'fix: ','添加测试':'test: ','自定义':d.custom}[d.template]
 if(prefix)r.draft=prefix+r.draft
 if(d.signoff&&!r.draft.includes('Signed-off-by:'))r.draft+='\n\nSigned-off-by: '+d.author+' <'+d.email+'>'
 paint()},'应用');break
 case 'stage':case 'unstage':case 'toggleStage':if(f)moveFile(group,choice);else guard();break
 case 'all':case 'unAll':moveFile(a==='all'?'pending':'staged',0,true);break
 case 'applyLines':case 'applyHunk':applyLines(working()?(group==='pending'?'lineStage':'lineUnstage'):'reverse',a==='applyHunk');break
 case 'lineStage':case 'lineUnstage':case 'lineDiscard':case 'reverse':applyLines(a);break
 case 'discard':case 'ignore':case 'untrack':{
 const files=working()&&f?[f]:[...r.pending,...r.staged]
 if(!files.length)return guard()
 modal(label,wrap(files.map((x,i)=>tick('p'+i,esc(x.path),true)).join(''))+(a==='ignore'?field('pattern','忽略规则',files[0].path):'')+note(a==='discard'?'丢弃后，所选文件的未提交更改将被移除。':'本地文件仍会保留。'),d=>{
 const del=files.filter((x,i)=>d['p'+i]);if(!del.length)return trouble('请至少选择一个文件。')
 for(let key of ['staged','pending'])r[key]=r[key].filter(x=>!del.includes(x))
 if(a==='ignore')addTo(r.pending,{path:'.gitignore',status:'M',lines:['+'+d.pattern],start:1})
 if(a==='untrack')del.forEach(x=>addTo(r.staged,{...x,status:'D'}))
 pick(r.pending.length?'pending':'staged',0);good('已'+label+' '+del.length+' 个文件')
 },label,{danger:a==='discard'});break}
 case 'fileLog':if(!f)return guard();setPage('history');focusPath=f.path;r.rev=rows()[0]?.id||r.rev;paint(false);break
 case 'blame':if(!f)return guard();blaming=!blaming;fullDiff=blaming;paint();break
 case 'quick':case 'openFile':if(!f)return guard();modal(f.path,`<div class="preview">${diffHTML(f,true)}</div>`,null,'完成',{wide:true});break
 case 'restoreFile':if(!f)return guard();confirmIt('还原这个版本？',`${path} 将恢复到 ${r.rev}。`,'还原',()=>{addTo(r.pending,f);setPage('status')});break
 case 'copyPath':copyText(r.path+'/'+path);break
 case 'copyLines':copyText(marked.map(i=>f.lines[i]).join('\n'));break
 case 'copyId':copyText(r.rev);break
 case 'copyRef':copyText(target);break
 case 'copyRemote':copyText(r.url);break
 case 'jump':case 'compareTo':{
 const compare=a==='compareTo'
 if(!r.history.length)return toast('暂无可供选择的提交','info')
 modal(compare?'比较两个版本':'跳转到提交',field('value','分支、标签或 ID',compare?(target||parent(c)[0]||''):'','text','placeholder="输入名称或提交 ID" list="refs"')+`<datalist id="refs">${opt(refs(),'')}</datalist>`+wrap(r.history.slice(0,6).map(x=>btn('pickRef:'+x.id,`<span class="mono">${x.id}</span><span class="od-truncate fill">${esc(x.msg)}</span>`,'row')).join('')),d=>{
 const id=d.value&&resolveId(d.value)
 if(!id||!r.history.some(x=>x.id===id))return trouble('找不到该版本，请选择列表中的提交。','value')
 if(compare&&id===r.rev)return trouble('请选择不同的版本。','value')
 dismiss();scope='所有分支';query=focusPath='';selectRevision(id,compare)
 },compare?'对比':'跳转');break}
 case 'viewTree':{
 const fs=Array.from(new Map(r.history.slice(r.history.indexOf(c)).flatMap(x=>x.files).map(x=>[x.path,x])).values())
 modal('浏览仓库文件 · '+r.rev,wrap(fs.map(x=>`<div class="row">${fileKind(x.path)}<span class="fill mono">${esc(x.path)}</span>${btn('treeFile:'+x.path,'查看','link')}</div>`).join('')),null,'完成',{wide:true});break}
 case 'treeFile':{const x=r.history.flatMap(c=>c.files).find(f=>f.path===v);if(x)modal(x.path,`<div class="preview">${diffHTML(x,true)}</div>`,null,'完成',{extra:btn('viewTree','返回文件树'),wide:true});break}
 case 'commitInfo':if(c)modal('提交详情',`<h3>${esc(c.msg)}</h3>${note(c.note||'')}${wrap(`提交 ID　${c.id}<br>作者　${esc(c.author||people[c.who])}　${c.time}<br>父提交　${parent(c).join('、')||'无'}<br>${c.files.length} 个文件　${stats(c.files)}`)}${c.files.map(x=>`<div class="row"><span class="fill mono">${esc(x.path)}</span>${stats([x])}</div>`).join('')}`,null,'完成',{extra:btn('copyId','复制 ID','link')});break
 case 'verifyTag':case 'verifyCommit':notice('签名状态',a==='verifyTag'?(r.saved['sign'+target]?'附注标签带有签名。':'该标签没有独立签名。'):c?.signed?'提交带有示例签名。':'所选提交未签名。');break
 case 'columnSettings':{
 let arr=[['graph','图谱',96],['author','作者',128],['date','日期',128],['hash','提交 ID',96]]
 modal('历史记录列宽',arr.map(([k,t,w])=>field(k,t,parseInt(getComputedStyle(document.documentElement).getPropertyValue('--'+k))||w,'number')).join('')+note('提交说明会占用剩余宽度。双击表头分隔线也可还原列宽。'),d=>{arr.forEach(([k])=>resizeColumn(k,+d[k]));paint()},'应用',{extra:btn('resetColumns','恢复默认','link')});break}
 case 'avatar':modal('作者头像',`<div class="row">${avatar(+v,true)}${esc(people[+v])}</div>`+field('color','头像颜色',favoriteColors[v]||shades[v],'color')+btn('upload:'+v,'选择本地图片…','secondary')+tick('reset','恢复默认头像'),d=>{favoriteColors[v]=d.reset?shades[v]:d.color;if(d.reset)delete avImages[v];paint()},'保存');break
 case 'diffPrefs':modal('差异设置',field('font','字号',prefs.font,'number')+field('lines','上下文行数',prefs.lines,'number')+tick('wrap','自动换行',prefs.wrap),d=>{if(+d.font<9||+d.font>36||+d.lines<0)return trouble('字号应为 9–36，上下文行数不能为负数。');applyTheme(d)},'应用');break
 case 'push':case 'pull':case 'fetch':{
 if(!r.remote)return operate('remotes')
 const push=a==='push',fetch=a==='fetch'
 modal(label+'到'+(push?'远程仓库':'本地仓库'),field('remote','远程仓库',r.remote,[r.remote])+note(r.url)+
 (fetch?tick('all','抓取所有远程仓库',true)+tick('prune','清理已删除的远程分支'):push?wrap(Object.keys(r.refs).map((b,i)=>tick('b'+i,esc(b)+'　→　'+esc(r.remote+'/'+b),b===r.branch)).join('')):field('src','远程分支',r.branch,Object.keys(r.refs))+field('strategy','同步方式','合并',['合并','变基','仅快进']))+
 (push?tick('track','设置上游跟踪分支',true)+tick('tags','同时推送所有标签')+tick('force','强制推送（带租约）'):tick('tags','抓取所有标签',prefs.allTags)+tick('force','强制更新标签',prefs.forceTags)),d=>{
 let selected=Object.keys(r.refs).filter((x,i)=>d['b'+i])
 if(push&&!selected.length)return trouble('请至少选择一个分支。')
 dismiss();const run=()=>syncJob(a,d.remote,selected[0]||d.src||r.branch)
 if(d.force)confirmIt('确认强制更新？','可能覆盖目标引用，请确认后继续。','继续',run);else run()
 },label);break}
 case 'remotes':modal('管理远程仓库',nameField('远程名称',r.remote||'origin')+field('url','获取地址 *',r.url)+field('push','推送地址',r.pushUrl||r.url)+field('track','跟踪分支',r.branch,Object.keys(r.refs)),d=>{if(!d.name||!d.url)return trouble('请填写远程名称和地址。','url');r.remote=d.name;r.url=d.url;r.pushUrl=d.push;r.track=d.track;good('远程仓库已保存')},'保存',{extra:r.remote?btn('removeRemote','移除远程','link minus'):''});break
 case 'removeRemote':confirmIt('移除远程仓库？','本地文件和提交不受影响。','移除',()=>{r.url=r.remote='';good('已移除远程仓库')});break
 case 'branch':case 'renameBranch':{
 const rename=a==='renameBranch'
 modal(rename?'重命名分支':'创建分支',nameField('分支名称',rename?target:'')+(rename?'':refField('起始版本',target||r.refs[r.branch])+tick('switch','创建后检出分支',!r.bare)),d=>{
 if(!d.name||/[\s~^:?*\\]/.test(d.name)||d.name in r.refs)return trouble('请填写有效且未使用的分支名。','name')
 let id=rename?r.refs[target]:resolveId(d.ref);r.refs[d.name]=id||''
 if(rename){delete r.refs[target];if(r.branch===target)r.branch=d.name}
 collapsed.delete('branches');if(d.switch)checkout(d.name,id);else{scope='所有分支';paint()}toast(rename?'已重命名':'已创建 '+d.name)
 },rename?'保存':'创建分支',{extra:rename?'':btn('deleteBranch','批量删除…','link')});break}
 case 'deleteBranch':{
 const arr=Object.keys(r.refs).filter(x=>x!==r.branch)
 if(!arr.length)return notice('删除分支','当前没有可以删除的其他本地分支。')
 modal('删除分支',wrap(arr.map((x,i)=>tick('b'+i,esc(x),x===target)).join(''))+tick('force','允许删除尚未合并的分支'),d=>{let chosen=arr.filter((x,i)=>d['b'+i]);if(!chosen.length)return trouble('请勾选需要删除的分支。');confirmIt('确定删除分支？',chosen.join('、'),'删除',()=>{chosen.forEach(b=>delete r.refs[b]);scope='所有分支';good('已删除 '+chosen.length+' 个分支')})},'继续');break}
 case 'tag':modal('创建标签',nameField('标签名称')+refField('指向版本')+field('message','标签说明','','textarea')+tick('sign','创建签名附注标签')+tick('push','同时推送到远程仓库'),d=>{if(!d.name||d.name in r.tags)return trouble('请填写新的标签名。','name');r.tags[d.name]=resolveId(d.ref);r.saved['sign'+d.name]=d.sign;collapsed.delete('tags');good('已创建标签 '+d.name);if(d.push)syncJob('push',r.remote)},'创建');break
 case 'deleteTag':modal('删除 '+target,tick('local','从本地删除',true)+tick('remote','从远程删除'),d=>{if(!d.local&&!d.remote)return trouble('请选择删除位置。');if(d.local)delete r.tags[target];scope='所有分支';good('已删除所选标签')},'删除',{danger:true});break
 case 'checkoutNow':case 'track':case 'checkout':case 'merge':case 'rebase':{
 const co=['checkout','checkoutNow','track'].includes(a)
 const initial=target||((a==='checkout'||a==='merge')&&navTarget?.type==='commit'?r.rev:branchSource)
 modal(co?(r.hg?'更新工作副本':'检出分支或提交'):label,refField('目标版本',initial)+`<div id="pickDetail">${pickerInfo(initial)}</div>`+
 (co?field('newName','新分支名称','','text','placeholder="可选，留空直接检出"')+tick('track','跟踪远程分支',a==='track'):note('当前分支：'+r.branch)+tick('noff','保留合并记录',true)+tick('conflict','演示文件冲突')),
 d=>{if(d.newName&&d.newName in r.refs)return trouble('此分支已存在。','newName')
 let id=resolveId(d.ref)
 if(co){let b=d.newName||d.ref;if(d.track){r.track=d.ref;b=d.newName||b.split('/').slice(1).join('/')||b}checkout(b,id)}
 else{if(d.ref===r.branch)return trouble('请选择其他来源分支。','ref')
 if(d.conflict)startConflict(label,d.ref);else{pushRevision(label+' '+d.ref+' 到 '+r.branch,rev(id)?.files||[],{parents:[r.refs[r.branch],id]});setPage('history');good(label+'完成')}}},co?'检出':label,{wide:true});break}
 case 'refHistory':scope=target;r.page='history';selectRevision(resolveId(target));break
 case 'refDetail':notice(target,`${resolveId(target)||r.name} · ${r.path}`);break
 case 'stash':case 'stashFile':modal(r.hg?'搁置更改':'贮藏更改',field('name','说明','WIP on '+r.branch)+tick('keep','保留已暂存的更改')+tick('include','包含未跟踪的文件',true),d=>{
 let arr=a==='stashFile'&&f?[f]:[...r.pending,...(d.keep?[]:r.staged)].filter(x=>d.include||x.status!=='A')
 if(!arr.length)return trouble('没有可贮藏的文件。')
 r.stash.unshift({name:d.name||'WIP',files:clone(arr)});r.pending=r.pending.filter(x=>!arr.includes(x));r.staged=r.staged.filter(x=>!arr.includes(x));collapsed.delete('stashes');pick(r.pending.length?'pending':'staged',0);if(!changes())work=false;good('更改已保存到'+(r.hg?'搁置':'贮藏'))
 },r.hg?'搁置':'贮藏');break
 case 'inspectStash':{let st=r.stash[j];if(st)modal(st.name,st.files.map(x=>`<div class="preview">${diffHTML(x,true)}</div>`).join(''),()=>{dismiss();operate('applyStash')},'应用',{wide:true,extra:btn('popStash','弹出','link')+btn('dropStash','删除…','link')});break}
 case 'applyStash':case 'popStash':dismiss();r.stash[j]?.files.forEach(x=>addTo(r.pending,x));if(a==='popStash')r.stash.splice(j,1);setPage('status');good('已恢复更改');break
 case 'dropStash':confirmIt('删除贮藏？',target,'删除',()=>{r.stash.splice(j,1);good('已删除贮藏')});break
 case 'cherry':case 'revert':case 'reset':{
 const reset=a==='reset',title=reset?'重置当前分支':a==='cherry'?'拣选提交':'反向提交'
 modal(title,refField('提交',r.rev)+(reset?field('mode','重置方式','混合',['软重置','混合','硬重置'])+note('硬重置将同时移除工作区中尚未提交的更改。'):tick('commit','自动提交',true)),d=>{
 const id=resolveId(d.ref),x=rev(id)
 if(!x)return trouble('请选择有效的提交。')
 if(reset){r.rev=r.refs[r.branch]=id;if(d.mode==='硬重置'){r.pending=[];r.staged=[]}else if(d.mode==='混合'){r.staged.forEach(z=>addTo(r.pending,z));r.staged=[]}}
 else{let arr=clone(x.files);if(a==='revert')arr.forEach(z=>z.lines=z.lines.map(s=>s[0]==='-'?'+'+s.slice(1):s[0]==='+'?'-'+s.slice(1):s))
 if(d.commit)pushRevision((a==='cherry'?'':'反向提交：')+x.msg,arr);else arr.forEach(z=>addTo(r.staged,z))}
 setPage(reset||d.commit?'history':'status');good(title+'完成')
 },title,{danger:reset});break}
 case 'interactive':{
 const arr=r.history.slice(0,6)
 modal('交互式变基',refField(r.hg?'起始修订':'基底版本',arr.at(-1)?.id)+`<div class="group" id="sequence">${arr.map((x,i)=>`<div class="row sequence" data-rev="${x.id}">${ic('seqUp','up','上移')}${ic('seqDown','down','下移')}<select aria-label="操作">${opt(['pick','reword','edit','squash','fixup','drop'])}</select><span class="mono">${x.id}</span><input aria-label="提交说明" class="fill" value="${esc(x.msg)}"></div>`).join('')}</div>`+note('用上下箭头排列提交，选择 edit 会暂停变基，供你修改后继续。'),()=>{
 let out=[],pause=false
 $$('.sequence').forEach(el=>{let x=clone(rev(el.dataset.rev)),op=el.querySelector('select').value;x.msg=el.querySelector('input').value
 if(op==='drop')return
 if(op==='edit')pause=true
 if(['squash','fixup'].includes(op)&&out.length){out.at(-1).files.push(...x.files);if(op==='squash')out.at(-1).msg+=' · '+x.msg}else out.push(x)})
 if(!out.length)return trouble('请至少保留一次提交。')
 r.saved.rebase=clone(r.history);r.history.splice(0,arr.length,...out);r.rev=r.refs[r.branch]=out[0].id;if(pause)r.operation='交互式变基'
 setPage(pause?'status':'history');good(pause?'变基已暂停':'变基完成')
 },'开始变基',{wide:true});break}
 case 'resolve':case 'reopenConflict':{
 const reopen=a==='reopenConflict',list=reopen?r.resolved:r.conflicts
 if(!list.length)return toast('没有可处理的冲突','info')
 modal(reopen?'重新打开冲突':'解决冲突',field('path','文件',list[0],list)+(reopen?'':`<div class="preview">${diffHTML(r.pending.find(x=>x.status==='U')||getfile(0),true)}</div>`+field('mode','解决方式','使用当前分支',['使用当前分支','使用传入分支','标记为已解决','删除此文件'])),d=>{
 if(reopen){r.resolved=r.resolved.filter(x=>x!==d.path);r.conflicts.push(d.path);r.staged=r.staged.filter(x=>x.path!==d.path);r.pending.unshift({...getfile(0),status:'U'})}
 else{r.conflicts=r.conflicts.filter(x=>x!==d.path);r.resolved.push(d.path);r.pending=r.pending.filter(x=>x.path!==d.path);const next=getfile(0);if(d.mode==='删除此文件')next.status='D';if(d.mode==='使用当前分支')next.lines=next.lines.filter(x=>x[0]!=='+');addTo(r.staged,next)}
 setPage('status');good(reopen?'已重新打开冲突':'冲突已解决，可以继续操作')
 },reopen?'重新打开':'标记解决',{wide:true});break}
 case 'continue':case 'skip':case 'abort':{
 if(!r.operation)return
 if(r.operation==='二分查找'&&a!=='abort')return advanced('bisect')
 if(a==='continue'&&r.conflicts.length)return operate('resolve')
 const finish=()=>{
 if(a!=='continue'){
 if(r.saved.prior)Object.assign(r,r.saved.prior)
 if(r.operation==='交互式变基'&&r.saved.rebase){r.history=r.saved.rebase;r.rev=r.refs[r.branch]=r.history[0].id}
 }else if(r.resolved.length)pushRevision(r.operation+' '+r.mergeFrom,r.staged.splice(0))
 r.saved.prior=null;r.conflicts=[];r.resolved=[];r.operation='';setPage('history');good(a==='abort'?'操作已终止':a==='skip'?'已跳过当前提交':'操作已完成')
 }
 if(a==='abort')confirmIt('终止当前操作？','将恢复本次操作前的状态。','终止',finish);else finish()
 break}
 default:advanced(a,v,at)
 }
}
function pickerInfo(name){
 let c=rev(resolveId(name));if(!c)return note('当前仓库尚无提交。')
 return `<div class="preview"><div class="row choiceRow">${icon('branch',17)}<b>${c.id}</b><span class="od-truncate">${esc(c.msg)}</span></div>${c.files[0]?diffHTML(c.files[0],true):''}</div>`
}

