
const advancedSets={
 flow:['初始化','开始功能分支','完成功能分支','发布功能分支','跟踪功能分支','拉取功能分支','列出功能分支','开始发布分支','完成发布分支','开始热修复','完成热修复','开始支持分支'],
 lfs:['初始化','跟踪文件','取消跟踪','查看跟踪规则','获取对象','拉取','推送','检出','列出文件','加锁','解锁','查看文件锁','检查存储','清理','迁入 LFS','迁出 LFS'],
 submodule:['添加','初始化','更新','递归更新','同步','打开','移除','列出'],
 subtree:['添加','拉取','推送','拆分','合并','关联子树','解除关联','列出'],
 worktree:['添加','打开','移动','锁定','解锁','移除','清理','列出'],
 hg:['传入更改','传出更改','新建或移动书签','列出搁置','恢复搁置','创建分支','关闭当前分支','移植提交','反做提交','添加和移除','验证仓库','列出分支','管理路径','忘记文件','显示阶段','签署提交']
}
function toolDialog(a){
 const tt=a==='flow'&&r.hg?'Hg Flow':labels[a],list=advancedSets[a],key=({submodule:'modules',subtree:'trees',worktree:'worktrees'})[a]
 const arr=key?r[key]:r.saved[a]||[],last=arr[0]||''
 const extra=a==='flow'?field('engine','使用工具','系统 Git',r.hg?['Hg Flow']:['系统 Git','外部 git-flow'])+field('prod','生产分支',r.saved.prod||'main')+field('dev','开发分支',r.saved.dev||'develop')+field('prefix','功能分支前缀',r.saved.prefix||'feature/'):a==='lfs'?field('to','远程仓库',r.remote)+tick('all','包括所有引用')+tick('force','强制操作'):a==='hg'?field('sign','签名保存位置','本地',['本地','提交到 .hgsigs','稍后提交'])+field('incoming','拉取路径',r.url)+field('outgoing','推送路径',r.pushUrl||r.url):field('src',a==='worktree'?'新路径':'仓库地址',r.url)+tick('recursive',a==='worktree'?'创建新分支':'递归处理')+tick('force','强制操作')
 const scheme=a==='lfs'?'文件路径或规则':a==='flow'?'名称或版本':a==='hg'?'名称或说明':'本地路径'
 modal(tt,field('op','操作',list[0],list)+field('name',scheme,last||(a==='lfs'?'*.png':''))+field('rev','分支或修订',r.branch,refs())+extra+note(key?'现有记录：'+(arr.join('、')||'暂无'):'使用本地示例仓库演示该操作。'),d=>{
 const op=d.op,name=d.name
 if(/添加|移除|新建|开始|加锁|解锁|跟踪文件|拆分|移动|关联/.test(op)&&!name)return trouble('请填写'+scheme+'。','name')
 const execute=()=>{
 let result=name||d.rev
 if(key){
 if(op==='添加'||op==='关联子树'){if(!arr.includes(name))arr.push(name);collapsed.delete(key)}
 if(op==='移除'||op==='解除关联')r[key]=arr.filter(x=>x!==name)
 if(op==='移动'&&arr.includes(name))arr[arr.indexOf(name)]=d.src
 if(op==='拆分'&&name)r.refs[name]=resolveId(d.rev)
 if(op==='锁定'||op==='解锁')r.saved['lock'+name]=op==='锁定'
 if(op==='打开'&&name){let q=library.find(x=>x.path===name);if(!q){q=newRepo(name.split('/').pop());q.path=name;library.push(q)}return switchRepo(q)}
 if(op==='列出')result=arr.map(x=>x+(r.saved['lock'+x]?'　已锁定':'')).join('、')||'暂无记录'
 }else if(a==='flow'){
 Object.assign(r.saved,{dev:d.dev,prod:d.prod,prefix:d.prefix});r.refs[d.dev]??=r.rev;r.refs[d.prod]??=r.rev
 if(op.startsWith('开始')){let branch=(op.includes('发布')?'release/':op.includes('热修复')?'hotfix/':op.includes('支持')?'support/':d.prefix)+name;r.refs[branch]=r.rev;checkout(branch,r.rev);result=branch}
 if(op.startsWith('完成')){let prev=r.branch;r.branch=op.includes('功能')?d.dev:d.prod;pushRevision('完成 '+prev,rev()?.files||[]);if(!op.includes('功能')&&name)r.tags[name]=r.rev;if(prev!==r.branch)delete r.refs[prev]}
 if(op.startsWith('发布'))return syncJob('push',r.remote)
 if(op.startsWith('拉取'))return syncJob('pull',r.remote)
 if(op.startsWith('列出'))result=Object.keys(r.refs).filter(x=>x.startsWith(d.prefix)).join('、')||'暂无功能分支'
 }else if(a==='lfs'){
 let locks=r.saved.locks||[]
 if(op==='跟踪文件'&&!arr.includes(name))arr.push(name)
 if(op==='取消跟踪'&&arr.includes(name))arr.splice(arr.indexOf(name),1)
 if(op==='加锁'&&!locks.includes(name))locks.push(name)
 if(op==='解锁')locks=locks.filter(x=>x!==name)
 r.saved.locks=locks;r.saved.lfs=arr
 if(op==='查看文件锁')result=locks.join('、')||'暂无锁定文件'
 if(op==='列出文件'||op==='查看跟踪规则')result=arr.join('、')||'暂无跟踪规则'
 }else{
 if(op==='创建分支')return operate('branch')
 if(op==='新建或移动书签'&&!r.bookmarks.includes(name)){r.bookmarks.push(name);collapsed.delete('bookmarks')}
 if(op==='恢复搁置'||op==='列出搁置'){if(r.stash.length){navTarget={j:0,name:r.stash[0].name};return operate('inspectStash')}result='暂无搁置记录'}
 if(op==='反做提交'||op==='移植提交')return operate(op==='反做提交'?'revert':'cherry')
 if(op==='管理路径'){r.url=d.incoming;r.pushUrl=d.outgoing}
 if(op==='列出分支')result=Object.keys(r.refs).join('、')
 if(op==='签署提交'&&rev())rev().signed=true
 if(op==='显示阶段')result='draft'
 if(op==='关闭当前分支'&&Object.keys(r.refs).length>1){delete r.refs[r.branch];r.branch=Object.keys(r.refs)[0]}
 }
 record(tt+' · '+op,result);paint();notice(tt+' · '+op,'模拟结果：'+result)
 }
 if(/删除|移除|清理|迁入|迁出|关闭|忘记/.test(op)||d.force)confirmIt('确认'+op+'？',name||d.rev,'继续',execute)
 else{dismiss();execute()}
 },'执行')
}
function advanced(a,v='',at){
 if(advancedSets[a])return toolDialog(a)
 const title=labels[a]||a,p=prefs,x=r.prefs,common=(name,t,arr)=>field(name,t,p[name],arr),pref=(name,t)=>tick(name,t,p[name]),f=selectedFile()
 switch(a){
 case 'settings':modal('Gitaa 设置',wrap(common('look','外观',['跟随系统','浅色','深色'])+common('material','液态玻璃',['标准','透亮','降低透明度'])+common('stage','暂存视图',['上下分栏','单列表','自动调整'])+common('dbl','双击文件',['切换暂存状态','在编辑器中打开'])+field('fetch','自动抓取间隔（分）',p.fetch,'number')+note('间隔设为 0 时关闭自动抓取。'))+
 fold('仓库与隐私',pref('open','完成克隆后打开仓库')+pref('gravatar','使用 Gravatar 头像')+pref('trust','首次打开仓库时确认信任')+tick('resetTrust','清除已保存的信任记录'))+
 fold('差异与历史',field('font','差异字号',p.font,'number')+field('lines','上下文行数',p.lines,'number')+pref('spaces','忽略空白更改')+pref('whitespace','标记空格和制表符')+pref('wrap','长行自动换行')+pref('remote','显示远程分支')+pref('tree','树状显示文件')+pref('tags','在图谱显示标签')+pref('tagOrder','标签按版本降序')+pref('collapse','初始折叠分支列表')+tick('date','按日期排序',order==='日期顺序'))+
 fold('提交与同步',pref('sign','默认对提交签名')+pref('allTags','抓取所有标签')+pref('forceTags','强制更新标签')),d=>{
 if(+d.font<9||+d.font>36||+d.lines<0||+d.lines>10000||+d.fetch<0)return trouble('请检查数值。字号为 9–36，行数为 0–10000，抓取间隔不能为负数。')
 if(d.resetTrust)library.forEach(b=>b.trusted=false)
 order=d.date?'日期顺序':'拓扑顺序';if(d.collapse)collapsed.add('branches');else collapsed.delete('branches')
 applyTheme(d);toast('偏好设置已保存')
 },'保存',{wide:true});break
 case 'repoSettings':case 'globalGit':{
 let cfg=a==='globalGit'?settings:x
 modal(title,wrap(field('author','用户名',cfg.author||people[0])+field('email','电子邮箱',cfg.email||'zhoujun@example.org')+field('defaultBranch','默认分支',cfg.defaultBranch||r.branch)+field('pull','拉取策略',cfg.pull,['合并','变基','仅快进'])+field('ending','换行转换',cfg.ending,['自动','仅输入时','关闭']))+
 fold('提交签名',field('format','签名类型',cfg.format,['OpenPGP','SSH','X.509'])+field('key','签名密钥',cfg.key)+field('allowed','SSH 签名者文件',cfg.allowed)+tick('sign','默认签名',cfg.sign))+
 fold('其他配置',field('template','提交模板',cfg.template)+field('ignore','忽略规则',cfg.ignore,'textarea')+field('diff','差异工具',cfg.diff)+field('merge','合并工具',cfg.merge))+
 (a==='repoSettings'?btn('remotes','管理远程仓库…','link'):''),
 d=>{if(!d.author||!d.email.includes('@'))return trouble('请输入有效的用户名和邮箱。','email')
 if(a==='globalGit')return confirmIt('保存全局 Git 设置？',d.author+' <'+d.email+'>，默认分支 '+d.defaultBranch+'。本原型仅保存模拟值。','保存',()=>{settings=d;good('全局设置已保存')},false)
 Object.assign(x,d);r.sign=d.sign;good('仓库设置已更新')
 },'保存',{wide:true,extra:a==='repoSettings'?btn('settings','Gitaa 设置','link'):''});break}
 case 'repoInfo':modal('仓库信息',wrap(`<b>${esc(r.name)}</b><code>${esc(r.path)}</code>`+note([r.hg?'Mercurial':'Git',r.branch,r.history.length+' 条提交',Object.keys(r.refs).length+' 个分支'].join(' · '))+note(r.url)),null,'完成');break
 case 'signingKey':modal('选择 OpenPGP 签名密钥',field('key','本地身份','',['周俊 · 示例签名身份','构建服务 · 示例签名身份'])+tick('sign','在本仓库默认签名',true),d=>{Object.assign(x,d,{format:'OpenPGP'});r.sign=d.sign;good('已更新签名偏好')},'选择');break
 case 'networkSettings':case 'tools':case 'ssh':{
 const cfg=settings[a]||{},names={networkSettings:['HTTP 代理','HTTPS 代理','例外主机','PEM 证书包'],tools:['Git','Mercurial','Git Flow','GNU getopt','Git LFS','git-subtree','GnuPG','SSH','编辑器','外部差异工具','外部合并工具'],ssh:['公钥文件','私钥文件路径','SSH 代理','主机别名']}[a]
 modal(title,(a==='networkSettings'?field('mode','网络模式',cfg.mode,['继承环境','直接连接','系统代理','手动指定']):a==='ssh'?field('mode','操作',cfg.mode,['指定已有密钥','生成新密钥','添加到代理','查看公钥','移除密钥']):'')+names.map((n,i)=>field('f'+i,n,cfg['f'+i]||({Git:'/usr/bin/git',SSH:'/usr/bin/ssh'})[n]||'')).join('')+note('只记录示例配置，不会读写本机系统设置。'),d=>{settings[a]=d;good(title+'已更新')},'保存',{extra:a==='tools'?btn('diagnose','诊断…','link'):''});break}
 case 'commands':modal('命令历史',r.log.length?wrap(r.log.map(l=>`<div><div class="row"><small class="mono">${l.time}</small><b>${esc(l.title)}</b></div>${note(l.note)}</div>`).join('')):blank('terminal','本次会话还没有命令',note('提交、推送或刷新后可在这里查看结果。')),null,'完成',{wide:true,extra:btn('clearCommands','清空记录','link','',!r.log.length)});break
 case 'clearCommands':r.log=[];advanced('commands');break
 case 'bisect':if(r.operation==='二分查找'){
 const cur=r.history[r.saved.mid]
 modal('二分查找 · 测试当前版本',note(cur.id+'　'+cur.msg)+field('state','测试结果','正常',['正常','有问题','跳过']),d=>{
 if(d.state==='有问题')r.saved.lo=r.saved.mid;else r.saved.hi=r.saved.mid
 if(r.saved.hi-r.saved.lo<=1){r.operation='';r.rev=r.hg?cur.id:r.saved.start;paint();notice('查找结束','可能引入问题的提交：'+r.history[r.saved.lo].id)}
 else{r.saved.mid=Math.floor((r.saved.hi+r.saved.lo)/2);r.rev=r.history[r.saved.mid].id;paint();advanced('bisect')}
 },'继续',{extra:btn('abort','终止查找','link')})
 }else{const arr=r.history.map(c=>c.id)
 modal('二分查找',field('good','已知正常',arr.at(-1),arr)+field('bad','有问题',arr[0],arr),d=>{
 let hi=arr.indexOf(d.good),lo=arr.indexOf(d.bad)
 if(hi<=lo)return trouble('正常版本应早于有问题的版本。')
 Object.assign(r.saved,{hi,lo,start:r.rev,mid:Math.floor((hi+lo)/2)})
 r.operation='二分查找';r.rev=arr[r.saved.mid];setPage('history');advanced('bisect')
 },'开始查找')}
 break
 case 'createPatch':case 'applyPatch':case 'archive':case 'exportFile':{
 const apply=a==='applyPatch',archive=a==='archive',def=archive?r.name+'.zip':a==='exportFile'?f?.path||'file.txt':'changes.patch'
 modal(title,field('path',apply?'补丁文件':'文件名',def)+(archive?field('type','归档格式','ZIP',['ZIP','TAR','TAR.GZ'])+field('ref','版本',r.rev,refs()):apply?field('content','补丁内容','-old value\n+new value','textarea')+tick('reverse','反向应用')+tick('staged','应用到暂存区'):tick('only','仅导出所选文件',!!f))+note('导出保存在本次模拟会话中，不读写实际文件。'),d=>{
 if(!d.path)return trouble('请填写文件名。','path')
 if(apply){if(!d.content)return trouble('请提供补丁内容。','content');addTo(d.staged?r.staged:r.pending,{path:f?.path||'sample.txt',start:1,status:'M',lines:d.content.split('\n').map(s=>d.reverse?(s[0]==='+'?'-':'+')+s.slice(1):s)});setPage('status')}
 else r.saved[d.path]=clone(d.only&&f?[f]:comparison())
 good(title+'完成',d.path)
 },apply?'应用':'导出');break}
 case 'accounts':{
 let idx=v===''?0:+v,account=accounts[idx]
 modal('托管账户',`<div class="od-cluster">${accounts.map((x,i)=>btn('accounts:'+i,esc(x.name),i===idx?'minimal':'link')).join('')}${btn('accounts:-1','＋ 添加账户','link')}</div>`+
 field('service','托管服务',account?.service,hosting)+field('name','账户名称 *',account?.name)+field('org','组织或工作区',account?.org)+field('host','服务地址',account?.host)+field('auth','认证方式','访问令牌',['访问令牌','浏览器授权','SSH'])+field('sample','授权状态','模拟授权成功',['模拟授权成功','拒绝访问','连接失败'])+note('演示授权流程，无需输入真实令牌或密码。'),d=>{
 if(!d.name)return trouble('请填写账户名称。','name')
 if(d.sample!=='模拟授权成功')return trouble(d.sample+'，请检查授权方式及服务地址。','auth')
 if(account)accounts[idx]=d;else accounts.push(d)
 remoteAccount=Math.max(0,accounts.indexOf(d));good('已保存托管账户')
 },'授权并保存',{extra:account?btn('removeAccount:'+idx,'移除账户…','link'):''});break}
 case 'removeAccount':confirmIt('移除账户？','将从模拟账户列表中移除此项。','移除',()=>{accounts.splice(+v,1);remoteAccount=0;paint()});break
 case 'newRemote':case 'pr':{
 const pr=a==='pr'
 if(!accounts.length)return advanced('accounts')
 modal(title,field('account','托管账户',accounts[remoteAccount]?.name,accounts.map(z=>z.name))+field('name',pr?'请求标题 *':'仓库名称 *',pr?rev()?.msg:'')+(pr?field('src','源分支',r.branch,Object.keys(r.refs))+field('dst','目标分支',Object.keys(r.refs).find(x=>x!==r.branch),Object.keys(r.refs))+field('desc','说明','','textarea')+tick('draft','保存为草稿'):field('org','组织或项目',accounts[remoteAccount]?.org)+tick('private','私有仓库',true)),d=>{
 if(!d.name)return trouble('名称不能为空。','name')
 if(pr){if(d.src===d.dst)return trouble('源分支和目标分支必须不同。','dst');r.prs.push(d);good('已创建模拟拉取请求')}
 else{hosted.push(d.name);goHome('remote');toast('已创建远程仓库')}
 },'创建');break}
 case 'prs':modal('拉取请求',r.prs.length?wrap(r.prs.map((d,i)=>`<div class="stack"><b>#${i+1}　${esc(d.name)}</b>${note(d.src+' → '+d.dst+(d.draft?' · 草稿':' · 打开'))}${note(d.desc)}</div>`).join('')):blank('merge','此仓库暂无拉取请求'),null,'完成',{extra:btn('pr','创建拉取请求','link')});break
 case 'custom':modal('自定义操作',customs.map((x,i)=>`<div class="row">${btn('run:'+i,esc(x.name),'link')}<div class="fill"></div>${ic('removeCustom:'+i,'trash','移除操作')}</div>`).join('')+field('name','名称 *')+field('app','程序路径 *','/usr/bin/git')+field('args','逐行参数','log\n$SHA','textarea')+field('shortcut','快捷键 ⌥⌘','G')+note('可用变量：$REPO、$FILE、$FILES、$STAGED_FILES、$BRANCH、$REMOTE、$SHA。只预览参数，不执行程序。'),d=>{
 if(!d.name||!d.app.startsWith('/')||!/^[a-z0-9]$/i.test(d.shortcut))return trouble('请填写名称、完整路径和一位字母或数字快捷键。')
 customs.push(d);good('已添加自定义操作')
 },'添加');break
 case 'removeCustom':customs.splice(+v,1);advanced('custom');break
 case 'run':{const cmd=customs[+v],args=cmd.args.replace(/\$(REPO|FILES|FILE|STAGED_FILES|BRANCH|REMOTE|SHA)/g,(_,k)=>({REPO:r.path,FILES:[...r.staged,...r.pending].map(z=>z.path).join(' '),FILE:f?.path||'',STAGED_FILES:r.staged.map(z=>z.path).join(' '),BRANCH:r.branch,REMOTE:r.remote,SHA:r.rev})[k]);notice(cmd.name,cmd.app+' '+args);break}
 case 'web':case 'terminal':case 'finder':case 'externalDiff':case 'externalMerge':case 'gitDocs':case 'installGuide':
 {const dest=a==='gitDocs'?'https://git-scm.com/docs':a==='installGuide'?'在 Gitaa 设置中选择 Git、Mercurial、GnuPG、SSH 和外部工具的安装路径。':a==='web'?r.url||'尚未配置远程地址':r.path+(['externalDiff','externalMerge'].includes(a)&&f?'/'+f.path:'')
 modal(title,note('外部跳转预览，不会启动本机程序。')+wrap(`<code>${esc(dest)}</code>`),null,'完成',{extra:btn('copyDest:'+dest,'复制内容','link')});break}
 case 'copyDest':copyText(v);dismiss();break
 case 'diagnose':modal('外部工具诊断',note('以下为模拟环境，不读取本机安装情况。')+wrap(['Git','Mercurial','Git Flow','Git LFS','GnuPG','SSH','外部合并工具'].map((x,i)=>`<div class="row between"><b>${x}</b><span>${i===6?'未指定路径':'可用'}</span></div>`).join('')),null,'完成',{extra:btn('tools','配置工具…','link')});break
 case 'help':modal('Gitaa 使用帮助',note('点击分支筛选历史，双击检出。按住 ⌘ 选择两条提交进行对比。在文件状态页拖动或双击文件可切换暂存。右键打开上下文菜单。')+Object.entries(catalog).map(([name,arr])=>fold(name,arr.filter(Boolean).map(([t,k,s])=>`<div class="row between">${btn('helpAct:'+k,t,'link','',disabled(k))}<span>${s}</span></div>`).join(''))).join(''),null,'完成');break
 case 'about':modal('关于 Gitaa',`<div class="blank"><img src="assets/Gitaa.png" width="96" height="96" alt="Gitaa"><h2>Gitaa</h2>${note('面向 Mac 的 Git 与 Mercurial 客户端。')}${note('交互设计原型 · 示例仓库仅在当前页面内变更。')}</div>`,null,'完成');break
 default:toast('请先选择适用的仓库或文件','info')
 }
}

