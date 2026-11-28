import re,os,sys
QT='<deepwater>/src'; CR='<scratchpad>/cross-wt/cross/src-tauri/src'
def block(t,i):
    # from index of '(' return text until matching ')', skipping strings
    d=0;j=i;n=len(t)
    while j<n:
        c=t[j]
        if c=='"':
            j+=1
            while j<n and t[j]!='"':
                if t[j]=='\\': j+=1
                j+=1
        elif c=='/' and t[j:j+2]=='//':
            j=t.find('\n',j)
        elif c in '([{': d+=1
        elif c in ')]}':
            d-=1
            if d==0: return t[i:j+1]
        j+=1
    return t[i:]
def strs(s): return re.findall(r'"((?:[^"\\]|\\.)*)"',s)
def walk(r,e):
    for d,_,fs in os.walk(r):
        for f in fs:
            if f.endswith(e): yield os.path.join(d,f)
Q={}
for p in walk(QT,('.cpp','.h')):
    if p.endswith(('net/Sources.cpp','net/Sources.h')): continue
    t=open(p,errors='ignore').read()
    for m in re.finditer(r'Registrar\s+\w+\s*\(',t):
        b=block(t,m.end()-1)
        arrays=re.findall(r'\{((?:\s*"(?:[^"\\]|\\.)*"\s*,?)+)\}',b)
        ss=strs(b)
        if len(ss)<2: continue
        hosts=strs(arrays[0]) if arrays else []
        pages=strs(arrays[-1]) if len(arrays)>1 else []
        acc=re.search(r'Access::(\w+)\s*,\s*(\d+)',b)
        e=Q.setdefault(ss[0],dict(h=set(),p=set(),pace=0,acc=set(),at=[]))
        e['h']|=set(x.lower() for x in hosts); e['p']|=set(pages)
        if acc: e['pace']=max(e['pace'],int(acc.group(2))); e['acc'].add(acc.group(1))
        e['at'].append(os.path.relpath(p,QT)+':'+str(t[:m.start()].count('\n')+1))
C={}
for p in walk(CR,('.rs',)):
    t=open(p,errors='ignore').read()
    if 'sources' not in t: continue
    consts={m.group(1):strs(m.group(2)) for m in re.finditer(r'const (\w+): &\[&str\] = &\[([^\]]*)\]',t)}
    for m in re.finditer(r'(?:Source\s*\{\s*id:\s*"[^"]+"|\bd\(\s*"[^"]+",\s*")',t):
        if m.group(0).startswith('Source'):
            st=t.rfind('{',0,m.end()); b=block(t,st)
            id_=re.search(r'id:\s*"([^"]+)"',b).group(1)
            hm=re.search(r'hosts:\s*&\[([^\]]*)\]',b); hosts=strs(hm.group(1)) if hm else []
            pm=re.search(r'pages:\s*(?:&\[([^\]]*)\]|(\w+))',b)
            pages=(strs(pm.group(1)) if pm.group(1) is not None else consts.get(pm.group(2),['?'+pm.group(2)])) if pm else []
            pc=re.search(r'pace_ms:\s*(\d+)',b); pace=int(pc.group(1)) if pc else 1000
            ac=re.search(r'Access::(\w+)',b); acc=ac.group(1) if ac else 'Keyless'
        else:
            st=m.start()+1; b=block(t,st)
            id_=strs(b)[0]
            arrs=re.findall(r'&\[([^\]]*)\]',b)
            hosts=strs(arrs[0]) if arrs else []
            pages=strs(arrs[1]) if len(arrs)>1 else None
            if pages is None:
                # pages: PAGE const or trailing ident
                tail=re.search(r',\s*(\w+)\s*\)\s*$',b)
                pages=consts.get(tail.group(1),[]) if tail else []
                if not pages and 'PAGE' in consts: pages=consts['PAGE']
            pc=re.search(r'\]\s*,\s*(\d+)',b); pace=int(pc.group(1)) if pc else -1
            acc='Keyless'
        e=C.setdefault(id_,dict(h=set(),p=set(),pace=0,acc=set(),at=[]))
        e['h']|=set(x.lower() for x in hosts); e['p']|=set(pages); e['pace']=max(e['pace'],pace); e['acc'].add(acc)
        e['at'].append(os.path.relpath(p,CR)+':'+str(t[:m.start()].count('\n')+1))
for k in sorted(Q):
    q=Q[k]; c=C.get(k)
    if not c: print('MISSING',k,q['at']); continue
    diffs=[]
    if q['h']!=c['h']: diffs.append('hosts qt-only=%s cross-only=%s'%(sorted(q['h']-c['h']),sorted(c['h']-q['h'])))
    if q['p']!=c['p']: diffs.append('pages qt-only=%s cross-only=%s'%(sorted(q['p']-c['p']),sorted(c['p']-q['p'])))
    if q['pace']!=c['pace']: diffs.append('pace qt=%s cross=%s'%(q['pace'],c['pace']))
    if q['acc']!=c['acc'] and not (c['acc']=={'Keyless'} and q['acc']=={'Keyless'}): diffs.append('access qt=%s cross=%s'%(q['acc'],c['acc']))
    if diffs: print(k,'|',q['at'][0],'|',c['at'][0],'\n   '+'\n   '.join(diffs))
