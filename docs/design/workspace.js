
const $=s=>document.querySelector(s), $$=s=>Array.from(document.querySelectorAll(s))
const esc=s=>String(s??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]))
const icon=(name,n)=>`<svg aria-hidden="true" class="od-icon" ${n?`style="--od-icon-size:${n}px"`:''} viewBox="0 0 24 24" fill="${name==='theme'?'currentColor':'none'}" stroke="currentColor" stroke-width="${name==='more'?3.4:1.75}" stroke-linecap="round" stroke-linejoin="round"><path d="${glyph[name]||glyph.file}"/></svg>`
const btn=(a,html,cls='',title='',dis=false)=>`<button type="button" class="${cls}" data-act="${esc(a)}" ${title?`title="${esc(title)}" aria-label="${esc(title)}"`:''} ${dis?'disabled':''}>${html}</button>`
const ic=(a,i,t,d)=>btn(a,icon(i),'ic',t,d)
const finder=(id,val,label,k='')=>`<label class="finder">${icon('search')}<input type="search" autocomplete="off" id="${id}" placeholder="${label}" aria-label="${label}" value="${esc(val)}">${k?`<kbd>${k}</kbd>`:''}</label>`
const opt=(arr,v)=>arr.map(x=>`<option ${v===x?'selected':''}>${esc(x)}</option>`).join('')
const sel=(key,arr,v,title)=>`<select aria-label="${title}" title="${title}" data-set="${key}">${opt(arr,v)}</select>`
const check=(key,label,on)=>`<label><input data-set="${key}" type="checkbox" ${on?'checked':''}>${label}</label>`
const blank=(i,t,more='')=>`<div class="blank">${icon(i)}<b>${esc(t)}</b>${more}</div>`
const split=(key,axis,label)=>`<div role="separator" aria-orientation="${axis==='x'?'vertical':'horizontal'}" aria-label="${label}" tabindex="0" class="handle ${axis}" data-split="${key}" title="拖动调整${label}，双击还原"></div>`
const clone=o=>JSON.parse(JSON.stringify(o))
function getfile(i){let [path,status,lines,start]=samples[i];return {path,status,lines:[...lines],start}}
function newRepo(name,hg=false,empty=false){
 let history=empty?[]:seed.map(([id,msg,who,time,lane,ref],idx)=>({id,msg,who,time,lane,ref,index:idx,files:([[0,1,2,3],[4,1],[4],[5],[0,2],[3],[6],[7],[8,3],[8],[6],[10],[1],[4],[11],[3],[3,8]][idx]).map(getfile)}))
 let branch=hg?'default':'main'
 return {name,hg,branch,path:'/Users/demo/Projects/'+name,history,refs:empty?{[branch]:''}:{[branch]:'8f3a2c1',develop:'9ca4f08','feature/search':'d4b6e80','fix/refresh':'5e21bd6'},tags:empty?{}:{'v1.2.0':'f65db92','v1.1.0':'c92705b'},remote:empty?'':hg?'default':'origin',url:empty?'':`https://example.org/team/${name}${hg?'':'.git'}`,ahead:empty?0:2,behind:0,remoteHead:'d4b6e80',page:empty?'status':'history',rev:history[0]?.id||'',second:'',staged:empty?[]:[getfile(9)],pending:empty?[]:[getfile(6),getfile(10)],draft:'',stash:empty?[]:[{name:'调整侧栏间距',files:[getfile(5)]}],operation:'',conflicts:[],resolved:[],last:'刚刚',filters:{},prefs:{},log:[],tab:name,modules:[],trees:[],worktrees:[],bookmarks:hg?['stable']:[],prs:[],branchesOpen:{},saved:{},trusted:true}
}
const library=[newRepo('Gitaa'),newRepo('gitaa-web'),newRepo('hg-demo',true),newRepo('design-kit',false,true)]
const tabs=library.slice(0,3)
const webIcon={path:'public/Gitaa.png',status:'A',binary:true,lines:[],start:1}
library[1].history[0].msg='为下载页添加 Gitaa 应用图标'
library[1].history[0].files=[webIcon,getfile(3)]
library[1].pending=[clone(webIcon)]
library[1].staged=[]
library[1].history[1].msg='合并站点搜索与文档更新'
library[1].modules=['shared-ui']
library[1].trees=['docs']
library[2].history[0].msg='更新工作副本与搁置记录'
library[2].history[0].files=[getfile(4),getfile(6)]
library[2].history[1].msg='合并开发分支到 default'
library[2].history[0].signed=true
library[2].pending.push({...getfile(2),path:'tests/changes.rs'})
let r=tabs[0],home='',navQ='',query='',searchKind='提交说明',fileQ='',folderQ='',scope='所有分支',order='日期顺序',hiddenSide=false,openSide=false,fullDiff=false,work=false,choice=0,group='pending',marked=[],fileFilter='全部文件',focusPath='',activeNav='',activeFolder='全部',showFileSearch=false,blaming=false,busy=null,folderSort=false,folderGroup='',collapsed=new Set(['tags','remote','stashes','modules','trees','bookmarks']),accounts=[{name:'Gitaa Team',service:'GitHub',org:'gitaa'}],customs=[],favoriteColors={},prefs={look:'跟随系统',material:'标准',remote:true,tags:true,wrap:false,font:12,lines:3,stage:'上下分栏',trust:true,open:true,tree:false,theme:'跟随系统',fetch:0},settings={},avImages={},clip='',drag=null,navTarget=null
try{Object.assign(prefs,JSON.parse(localStorage.getItem('gitaa-demo-look')||'{}'))}catch{}
const systemDark=matchMedia('(prefers-color-scheme:dark)')
function theme(){
 const h=document.documentElement;h.dataset.look=(prefs.look==='深色'||prefs.look==='跟随系统'&&systemDark.matches)?'dark':'light';h.dataset.material=prefs.material;h.style.setProperty('--font',(+prefs.font||12)+'px')
 try{localStorage.setItem('gitaa-demo-look',JSON.stringify(prefs))}catch{}
}
systemDark.addEventListener('change',theme)
const working=()=>r.page==='status'||work
const changes=()=>new Set([...r.pending,...r.staged].map(f=>f.path)).size
const rev=(id=r.rev)=>r.history.find(c=>c.id===id)||r.history[0]
const parent=c=>c?.parents|| (c?.index===1?['a29f7de','d4b6e80']:c?.index===2?['63ed5a2']:c?.index===6?['9ca4f08']:c?.index===8?['32c9a8e','317ab04']:[r.history[r.history.indexOf(c)+1]?.id].filter(Boolean))
function comparison(){
 if(!r.second)return rev()?.files||[]
 const a=r.history.indexOf(rev()),b=r.history.indexOf(rev(r.second))
 let files=new Map()
 r.history.slice(Math.min(a,b),Math.max(a,b)).forEach(c=>c.files.forEach(f=>files.set(f.path,f)))
 return [...files.values()]
}
const selectedFile=()=>working()?r[group][choice]:comparison()[choice]
const countLines=(fs,sign)=>fs.reduce((n,f)=>n+f.lines.filter(l=>l[0]===sign).length,0)
const stats=fs=>`<span class="plus od-nowrap">+${countLines(fs,'+')}</span><span class="minus od-nowrap">−${countLines(fs,'-')}</span>`
function avatar(i,big=false){return `<span class="avatar ${big?'large':''}" style="--hue:${favoriteColors[i]||shades[i]}">${avImages[i]?`<img style="width:100%;height:100%;border-radius:50%;object-fit:cover" alt="${esc(people[i])}" src="${avImages[i]}">`:esc(people[i].slice(-1))}</span>`}
const rule='<span class="splitmark"></span>'
function titleBar(){
 const all=home?[...tabs,{tab:'新标签页'}]:tabs
 return `<div class="lights">${btn('closeWin','×','','关闭窗口')}${btn('min','−','','最小化')}${btn('max','+','','切换全屏')}</div>${ic('toggleSidebar','side','显示或隐藏侧边栏  ⌥⌘S')}${rule}
 <div class="tabs">${all.map((t,i)=>`<div class="tab hot ${(!home&&t===r)||(home&&i===tabs.length)?'on':''}" data-tab="${i}">${btn('tab:'+i,icon(t.hg?'box':'folder')+`<span class="od-truncate">${esc(t.tab)}</span>`,'',t.path||'仓库浏览器')}${ic('closeTab:'+i,'close','关闭标签页')}</div>`).join('')}</div><div class="row">${ic('home','plus','新建标签页  ⌘T')}${ic('tabs','down','所有标签页')}</div>
 <div class="winlinks">${ic('commands','clock','命令历史  ⇧⌘L')}${ic('appearance','theme','外观与透明度')}${rule}${ic('appmenu','menu','操作菜单')}</div>`
}
function toolbar(){
 function pack(items,divs){
 return `<div class="tools">${items.map(([i,label,key=i],n)=>{
 if(r.hg&&!home){if(i==='fetch'){label='更新';key='checkout'}if(i==='flow')label='Hg Flow';if(i==='stash')label='搁置'}
 const qty=!home&&({commit:changes(),pull:r.behind,push:r.ahead}[i]||0)
 return (divs.includes(n)?rule:'')+btn(key,`<span class="symbol">${icon(i)}${qty?`<em>${qty}</em>`:''}</span><span>${label}</span>`,'tool '+((home?home===key:i==='commit'&&working())?'current':''),label,disabled(key))
 }).join('')}</div>`}
 return home?pack([['repo','本地','home'],['cloud','远程','remote'],['pull','克隆','clone'],['folder','添加','add'],['plus','创建','create']],[2]):pack(toolsLeft,[1,4,7])+pack(toolsRight,[2])
}
function disabled(a){
 if(['settings','globalGit','commands','tools','networkSettings','accounts','newRemote','ssh','custom','help','installGuide','diagnose','gitDocs','quit','hide','min','max','minimize','fullscreen','about','home','remote','clone','create','add','open','recent','closeTab','prevTab','nextTab','theme','paste','selectAll','undo','redo','copy','cut'].includes(a.split(':')[0]))return false
 if(home)return true
 if(r.bare&&['status','prepareCommit','commit','pull','merge','rebase','stash','discard','checkout','stage','unstage','resolve','reset','applyPatch','interactive','bisect','flow'].includes(a))return true
 if(r.hg&&['worktree','lfs','subtree','submodule','signingKey'].includes(a)||!r.hg&&a==='hg')return true
 if(['stash','discard'].includes(a)&&!changes()||['continue','skip','abort'].includes(a)&&!r.operation||a==='resolve'&&!r.conflicts.length||a==='reopenConflict'&&!r.resolved.length)return true
 if(['stage','unstage','toggleStage','commit','applyLines'].includes(a)&&!working())return true
 if(a==='applyLines'&&!marked.length||a==='stage'&&group==='staged'||a==='unstage'&&group!=='staged')return true
 if(busy&&['commit','pull','push','fetch','merge','checkout','branch','tag','rebase','stash','discard','flow'].includes(a))return true
 return false
}
function sidebar(){
 const nav=(id,i,t,tail='',extra='')=>btn(id,icon(i)+`<span class="fill od-truncate">${esc(t)}</span>`+tail,'nav '+extra,t)
 const head=(id,label,act='')=>`<div class="navhead">${btn('fold:'+id,icon(collapsed.has(id)&&!navQ?'right':'down')+label)}${act?ic(act,'plus','新建'+label):''}</div>`
 let side=head('workspace','工作区')
 if(!collapsed.has('workspace')||navQ)side+=[['status','files','文件状态'],['history','clock','历史记录'],['search','search','搜索']].map(([a,i,t])=>r.bare&&a==='status'?'':nav(a,i,t,a==='status'&&changes()?`<span class="count">${changes()}</span>`:'',r.page===a?'active':'')).join('')
 let sets=[['branches','分支','branch',Object.keys(r.refs),'branch'],['bookmarks','书签','bookmark',r.bookmarks],['tags','标签','tag',Object.keys(r.tags),'tag'],['remote','远程仓库','cloud',r.remote?[r.remote,...(r.branchesOpen.remote?Object.keys(r.refs).map(b=>r.remote+'/'+b):[])]:[],'remotes'],['stashes',r.hg?'搁置':'贮藏','tray',r.stash.map(s=>s.name),'stash'],['modules','子模块','box',r.modules],['trees','子树','tree',r.trees]]
 for(let [id,t,i,list,act] of sets){
 if(!list.length&&!['branches','tags','remote','stashes'].includes(id))continue
 const matches=list.map((x,j)=>[x,j]).filter(([x])=>x.toLowerCase().includes(navQ.toLowerCase()))
 if(navQ&&!matches.length)continue
 side+=head(id,t,act)
 if(!collapsed.has(id)||navQ)side+=matches.map(([x,j])=>{
 let cur=id==='branches'&&x===r.branch
 return nav('ref:'+id+':'+j,i,x&&id==='remote'&&j?'　'+x.split('/').slice(1).join('/'):x,(cur?`<span class="ahead row">${r.ahead?r.ahead+'↑':''}${r.behind?r.behind+'↓':''}${icon('check',14)}</span>`:id==='remote'&&!j?icon(r.branchesOpen.remote?'down':'right',12):''),'ref '+(cur?'current ':'')+(activeNav===id+':'+j?'pick':''))
 }).join('')||'<div class="small muted" style="padding:4px 16px">暂无记录</div>'
 }
 return `<div class="fill scroll" id="navlist">${side}</div>${finder('navQ',navQ,'筛选分支、标签…')}`
}
function historyBar(){
 const search=r.page==='search'
 return `<div class="row bar">${search?sel('searchKind',['提交说明','作者','文件路径',...(r.hg?[]:['代码变化'])],searchKind,'搜索类型'):sel('scope',['所有分支','当前分支',...Object.keys(r.refs),...Object.keys(r.tags),...(r.remote?[r.remote+'/'+r.branch]:[])],scope,'分支范围')}${search?'':`${r.hg?'':check('remote','显示远程分支',prefs.remote)}${sel('order',['日期顺序','拓扑顺序'],order,'排序方式')}`}${focusPath?btn('resetPath','× '+esc(focusPath.split('/').pop()),'minimal',focusPath):''}<div class="fill"></div>${finder('query',query,'搜索提交',search?'':'⌘F')}${btn('jump',icon('jump',14)+'跳转','', '跳转到提交  ⌘J')}</div>`
}
function rows(){
 let arr=r.history.slice()
 if(scope!=='所有分支'){
 const name=scope==='当前分支'?r.branch:scope
 const id=r.refs[name]||r.tags[name]||r.remoteHead
 arr=arr.slice(Math.max(0,arr.findIndex(c=>c.id===id))).filter(c=>c.lane===0||c.id===id||c.lane===rev(id)?.lane)
 }
 if(order==='拓扑顺序')arr.sort((a,b)=>((a.index===4?2.5:a.index??-1)-(b.index===4?2.5:b.index??-1)))
 if(focusPath)arr=arr.filter(c=>c.files.some(f=>f.path===focusPath))
 const q=query.trim().toLowerCase()
 if(q)arr=arr.filter(c=>(r.page==='search'?({'提交说明':c.msg+' '+c.id,'作者':people[c.who],'文件路径':c.files.map(f=>f.path).join(' '),'代码变化':c.files.flatMap(f=>f.lines).join(' ')})[searchKind]:[c.msg,c.id,people[c.who],c.ref].join(' ')).toLowerCase().includes(q))
 return arr
}
function graph(c,first,last,simple){
 const n=c?.index, lane=simple?0:c?.lane||0, x=k=>[24,41,58,41][k],t=shades
 let s=''
 const path=(d,col,dash=false)=>s+=`<path d="${d}" stroke="${col}" fill="none" stroke-width="2.1" ${dash?'stroke-dasharray="3 3"':''}/>`
 const line=(k,y1=-.2,y2=33.2)=>path('M'+x(k)+' '+y1+'V'+y2,t[k])
 if(c){
 if(first&&changes()&&!query&&!focusPath)path('M24 0V16.5','var(--hint)',true)
 line(0,first?16.5:-.2,last?16.5:33.2)
 if(!simple){
 if(n===1||n===8||n===11)path('M24 16.5C36 16.5 41 21 41 33.2',t[n===8?3:1])
 if(n>=2&&n<=4||n===12)line(1)
 if(n===5||n===13)path('M41 -.2Q41 16.5 24 16.5',t[1])
 if(n===6)line(2,16.5)
 if(n===7)path('M58 -.2C58 16 41 16.5 24 16.5',t[2])
 if(n===9)line(3)
 if(n===10)path('M41 -.2Q41 16.5 24 16.5',t[3])
 }
 }else path('M24 16.5V33.2','var(--hint)',true)
 let selected=c&&!work&&[r.rev,r.second].includes(c.id)
 s+=`<circle cx="${x(lane)}" cy="16.5" r="${selected?5.8:4.3}" fill="${c?t[lane]:'var(--paper)'}" stroke="${c?'var(--paper)':'var(--hint)'}" stroke-width="1.6" ${c?'':'stroke-dasharray="2 1.6"'}/>`
 if(selected)s+=`<circle cx="${x(lane)}" cy="16.5" r="2.2" fill="white"/>`
 return `<span class="graph"><svg aria-hidden="true" viewBox="0 0 88 33" preserveAspectRatio="none">${s}</svg></span>`
}
function logHTML(){
 const arr=rows(),simple=!!(query||focusPath||scope!=='所有分支'||order!=='日期顺序')
 const cols=['图谱','提交说明','作者','日期','提交 ID'],names=['graph','message','author','date','hash']
 let html=`<div class="loghead">${cols.map((x,i)=>`<span>${x}${i<4?`<i class="colgrip" data-split="${names[i]}" title="调整列宽"></i>`:''}</span>`).join('')}</div>`
 if(changes()&&!query&&!focusPath&&!r.bare)html+=`<div class="logrow hot workrow ${work?'selected':''}" data-act="work" tabindex="0" role="button">${graph(null)}<span class="message">未提交的更改 <span class="count">${changes()}</span></span><span></span><span></span><span></span></div>`
 if(!arr.length)return html+blank('search',query||focusPath?'没有匹配的提交':'暂无提交记录',btn(query||focusPath?'resetPath':'status',query||focusPath?'清除筛选':'查看文件状态','link'))
 return html+arr.map((c,j)=>{
 let labels=[]
 const ref=(txt,kind,col='',head=false)=>`<span class="refmark ${head?'head':''}" style="${col?'color:'+col:''}">${icon(kind)}<span class="od-truncate">${esc(txt)}</span></span>`
 Object.entries(r.refs).filter(([,v])=>v===c.id).forEach(([k])=>labels.push(ref(k,'branch',k===r.branch?'':(c.lane===1?'var(--green)':c.lane===2?'#a05bd2':'var(--blue)'),k===r.branch)))
 if(prefs.remote&&r.remote&&r.remoteHead===c.id)labels.push(ref(r.remote+'/'+r.branch,'cloud','var(--blue)'))
 if(prefs.tags)Object.keys(r.tags).filter(k=>r.tags[k]===c.id).forEach(k=>labels.push(ref(k,'tag','#b67718')))
 if(c.index===9)labels.push(ref(c.ref,'branch','#b67718'))
 let selected=!work&&[r.rev,r.second].includes(c.id)
 return `<div tabindex="0" role="button" aria-pressed="${selected}" data-act="rev:${c.id}" class="logrow hot ${selected?'selected':''}" title="${esc(c.msg)} · ${esc(people[c.who])} · ${c.time} · ${c.id}">${graph(c,j===0,j===arr.length-1,simple)}<span class="message">${labels.slice(0,2).join('')}<span class="od-truncate">${esc(c.msg)}</span></span><span class="row who">${avatar(c.who)}<span class="od-truncate">${esc(people[c.who])}</span></span><span class="when">${c.time}</span><span class="mono">${c.id}</span></div>`
 }).join('')
}
function fileKind(path){const ext=path.split('.').pop();return `<span class="kind ${ext==='rs'?'rs':''}">${icon(ext==='rs'?'code':'file')}</span>`}
function filesHTML(fs,g){
 let arr=fs.map((f,j)=>[f,j]).filter(([f])=>f.path.toLowerCase().includes(fileQ.toLowerCase())&&('全部文件'===fileFilter||fileFilter===({A:'新增',M:'修改',D:'删除',U:'冲突'})[f.status]))
 if(prefs.tree||folderSort)arr.sort((a,b)=>a[0].path.localeCompare(b[0].path))
 return arr.map(([f,j])=>{
 const p=f.path.split('/'),name=p.pop(),a=g!=='rev',on=choice===j&&(g===group||!a),selected=g==='staged'
 return `<div data-act="file:${g}:${j}" class="file hot ${on?'selected':''}" tabindex="0" role="button" draggable="${a}" title="${esc(f.path)}">${a&&prefs.stage==='单列表'?`<input type="checkbox" aria-label="暂存" data-act="toggle:${g}:${j}" ${selected?'checked':''}>`:''}${fileKind(f.path)}<span class="od-truncate fill">${prefs.tree?esc(f.path):esc(name)+`<span class="path">${esc(p.join('/'))}</span>`}</span><span class="badge ${f.status}">${f.status}</span>${a?ic('toggle:'+g+':'+j,selected?'minus':'plus',selected?'取消暂存':'暂存文件'):''}</div>`
 }).join('')||`<div class="muted small" style="text-align:center;padding:16px">${fs.length?'无匹配文件':g==='staged'?'拖入文件以暂存':'暂无文件'}</div>`
}
function description(){
 const c=rev(),fs=comparison()
 if(!c)return blank('clock','暂无提交详情')
 return `<section class="description scroll" id="desc"><h3>${r.second?`对比 ${r.rev} → ${r.second}`:esc(c.msg)}</h3><div class="row who">${btn('avatar:'+c.who,avatar(c.who,true),'','更改作者头像')}<div class="od-field"><b>${esc(people[c.who])}</b><small>${c.time.includes(':')&&c.time.length===5?'今天 ':''}${c.time}</small></div><div class="fill"></div>${btn('copyId',`<span class="mono">${r.rev}</span>`+icon('copy',13),'minimal','复制提交 ID')}</div>
 <div class="meta">${r.second?btn('stopCompare','结束对比','link'):`<span>父提交</span>${parent(c).map(id=>btn('rev:'+id,id,'link mono')).join('')||'无'}${btn('commitInfo','详情','link')}`}</div>${c.note?`<p>${esc(c.note)}</p>`:''}</section>${split('desc','y','提交详情')}
 <div class="filebar">${showFileSearch?finder('fileQ',fileQ,'搜索文件'):`<b>变更文件</b><span class="count">${fs.length}</span>${stats(fs)}`}<div class="fill"></div>${ic('findFile',showFileSearch?'close':'search','搜索文件')}${ic('layout',prefs.tree?'tree':'list','文件视图与排序')}${ic('fileMenu','more','更多文件操作')}</div>
 <div class="scroll fill" id="revfiles">${filesHTML(fs,'rev')}</div>`
}
function editFiles(){
 const part=g=>{const staged=g==='staged',fs=r[g],txt=r.hg?staged?'已选择':'未选择':staged?'已暂存':'未暂存'
 return `<section data-drop="${g}" id="${g}" class="col ${staged?'':'fill'}" ${staged&&prefs.stage==='自动调整'?`style="height:${Math.min(75,Math.max(22,fs.length*15+10))}%"`:''}><div class="filebar"><b>${txt}</b><span class="count">${fs.length}</span><div class="fill"></div>${btn(staged?'unAll':'all',r.hg?staged?'全不选':'全选':staged?'取消全部暂存':'全部暂存','link','',!fs.length)}</div><div id="${g}List" class="fill scroll">${filesHTML(fs,g)}</div></section>`}
 return prefs.stage==='单列表'&&!r.hg?`<div class="filebar"><b>更改</b>${btn('all','全部暂存','link')}${btn('unAll','全部取消','link')}</div><div class="scroll">${filesHTML(r.staged,'staged')+filesHTML(r.pending,'pending')}</div>`:part('staged')+split('stage','y','暂存区域')+part('pending')
}
function colorCode(t){
 return t.split(/("[^"]*"|\\b)/).map(s=>s.startsWith('"')?`<span class="str">${esc(s)}</span>`:esc(s).replace(/\b(fn|let|if|pub|struct|mut|return|use|self|impl|true|false|assert_eq)\b/g,'<span class="kw">$1</span>').replace(/(\b[A-Za-z_]\w*)(?=\(|::|&lt;)/g,'<span class="fn">$1</span>')).join('')
}
function diffHTML(f,fromDialog=false){
 if(!f)return blank('file',working()&&!changes()?'没有需要提交的更改':'选择文件查看差异')
 if(f.binary)return '<div class="filebar">'+icon('file',16)+'<b class="fill">'+esc(f.path)+'</b><span class="plus">新增图片</span>'+(fromDialog?'':ic('expand','expand',fullDiff?'退出放大':'放大差异'))+'</div><div class="blank scroll"><img width="128" height="128" style="width:min(128px,60%);height:auto" alt="Gitaa 应用图标" src="assets/Gitaa.png"><small>PNG　128 × 128</small></div>'
 let a=f.start,b=f.start,lines=f.lines.map((l,j)=>[l,j])
 if(prefs.spaces)lines=lines.filter(([l])=>l.trim().length>1)
 if(+prefs.lines<3)lines=lines.filter(([l,j])=>l[0]!==' '||f.lines.some((x,k)=>x[0]!==' '&&Math.abs(j-k)<=prefs.lines))
 const num=(v)=>`<span class="num">${v}</span>`,content=lines.map(([l,j])=>{
 const t=l[0],add=t==='+',sub=t==='-',text=prefs.whitespace?l.slice(1).replaceAll(' ','·'):l.slice(1)
 return `<div class="line ${add?'add':sub?'sub':''} ${prefs.wrap?'wrap':''} ${marked.includes(j)&&!fromDialog?'marked':''}" ${fromDialog?'':`data-line="${j}"`}>${blaming&&!fromDialog?btn('source:'+j,(r.history[j%Math.max(1,r.history.length)]?.id||'当前')+' '+esc(people[j%people.length]),'link mono'):''}${num(add?'':a++)}${num(sub?'':b++)}<span class="sign">${t}</span><span class="src">${colorCode(text)}</span></div>`
 }).join('')
 return `<div class="filebar">${fileKind(f.path)}<b class="od-truncate" title="${esc(f.path)}">${esc(f.path)}</b><div class="fill"></div>${stats([f])}${fromDialog?'':rule+ic('diffMenu','settings','差异设置')+ic('expand','expand',fullDiff?'退出放大':'放大差异')}</div>
 <div class="scroll fill code" id="${fromDialog?'previewCode':'lines'}"><div class="row hunk"><span class="od-truncate">@@ -${f.start},${a-f.start} +${f.start},${b-f.start} @@</span><div class="fill"></div>${fromDialog?'':btn(marked.length?'applyLines':'applyHunk',marked.length?'处理所选行':working()?group==='staged'?'取消暂存块':'暂存块':'反向应用块','','',prefs.spaces||r.hg||!!f.binary)}</div>${content}</div>`
}
function lower(){
 return `${fullDiff?'':`<div id="filePane" class="col">${working()?editFiles():description()}</div>${split('files','x','文件与差异')}`}<section class="diff fill col">${diffHTML(selectedFile())}</section>`
}
function composer(){
 return `<div id="composer" class="col"><div class="row">${avatar(0)}<b>${esc(r.prefs.author||people[0])}</b><span class="muted od-truncate">${esc(r.prefs.email||'zhoujun@example.org')}</span><div class="fill"></div>${ic('recentMsg','clock','最近的提交说明')}${btn('commitOptions','提交选项'+icon('down',11),'minimal')}</div><textarea id="draft" rows="2" placeholder="输入提交说明…" aria-label="提交说明">${esc(r.draft)}</textarea><div class="row">${r.remote?check('pushAfter','提交后立即推送到 '+esc(r.remote+'/'+r.branch),r.pushAfter):''}<div class="fill"></div>${r.amend?'修改上次提交':''}${btn('commit','提交'+(r.staged.length?' ('+r.staged.length+')':''),'primary','提交  ⌘↩',(!changes()&&!r.amend)||!!r.conflicts.length)}</div></div>`
}
function workspace(){
 return `${!hiddenSide?`<aside id="side" class="col ${openSide?'mobileOpen':''}">${sidebar()}</aside>${split('sidebar','x','侧边栏')}`:''}<section id="desk">
 ${r.operation?`<div class="busy"><b>${esc(r.operation)} 进行中</b><span class="fill">${r.conflicts.length?r.conflicts.length+' 个冲突待解决':'等待继续'}</span>${btn('resolve','解决冲突','link','',!r.conflicts.length)}${btn('continue','继续','link')}${btn('skip','跳过')}${btn('abort','终止')}</div>`:''}
 ${fullDiff?'':r.page==='status'?`<div class="row bar">${sel('fileFilter',['全部文件','修改','新增','删除','冲突'],fileFilter,'文件筛选')}${ic('layout',prefs.tree?'tree':'list','显示方式')}<div class="fill"></div>${finder('fileQ',fileQ,'搜索文件')}</div>`:`<section id="history" class="col">${historyBar()}<div class="fill scroll log" id="log">${logHTML()}</div></section>${split('history','y','历史记录')}`}
 <div id="lower" class="fill">${lower()}</div>${r.page==='status'&&!fullDiff?composer():''}</section>`
}
function footer(){
 return home?`${icon('repo',14)} Gitaa ${rule} ${library.length} 个本地仓库<div class="fill"></div>${btn('accounts','托管账户')}`:`${btn('branch',icon('branch')+esc(r.branch))}${rule}<span class="od-nowrap">${r.hg?'Mercurial':'Git'}</span><span class="od-truncate">${r.ahead?'↑ '+r.ahead+' 待推送':r.remote?'已同步':'仅本地'}${r.behind?'　↓ '+r.behind+' 待拉取':''}</span><div class="fill"></div>${busy?`<progress></progress>${esc(busy.label)}${btn('cancelJob','取消')}`:`<span class="od-truncate">${r.remote?'上次抓取：'+r.last:'本地仓库'}</span>${btn('refresh',icon('refresh'),'','刷新  ⌘R')}`}${rule}${btn('commands',icon('terminal')+'命令历史')}`
}
function paint(keep=true){
 let active=document.activeElement,focus=active?.id,pos=active?.selectionStart,scroll={}
 if(keep)$$('#app .scroll[id],#toolbar,.tabs').forEach(x=>scroll[x.id||'tabs']=[x.scrollLeft,x.scrollTop])
 theme()
 $('#titlebar').innerHTML=titleBar()
 $('#toolbar').innerHTML=toolbar()
 $('#view').innerHTML=home?browser():workspace()
 $('#bottom').innerHTML=footer()
 for(const [key,v] of Object.entries(scroll)){const el=key==='tabs'?$('.tabs'):document.getElementById(key);if(el){el.scrollLeft=v[0];el.scrollTop=v[1]}}
 if(focus&&active.closest?.('#app')===null&&document.getElementById(focus)){let el=document.getElementById(focus);el.focus({preventScroll:true});if(pos!=null&&el.setSelectionRange)el.setSelectionRange(pos,pos)}
 if(!keep)$('.tab.on')?.scrollIntoView({block:'nearest',inline:'nearest'})
}
paint(false)

