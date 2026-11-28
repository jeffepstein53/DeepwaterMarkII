import re,sys,os,json
qt,cr=sys.argv[1],sys.argv[2]
def walk(root,exts):
    for d,_,fs in os.walk(root):
        for f in fs:
            if f.endswith(exts): yield os.path.join(d,f)
Q={}
for p in walk(os.path.join(qt,'src'),('.cpp','.h')):
    if '/net/Sources' in p: continue
    t=open(p,errors='ignore').read()
    for m in re.finditer(r'Registrar\s+\w+\s*[({]\s*\{?',t):
        seg=t[m.end():m.end()+3000]
        # cut at end of statement
        end=seg.find('});')
        seg2=seg[:end if end>0 else 1500]
        strs=re.findall(r'"((?:[^"\\]|\\.)*)"',seg2)
        if not strs: continue
        acc=re.search(r'Access::(\w+)',seg2)
        line=t[:m.start()].count('\n')+1
        # keyName: last string literal right before closing if access Key? capture strings after pages list
        Q.setdefault(strs[0],[]).append(dict(pub=strs[1] if len(strs)>1 else '',acc=acc.group(1) if acc else '?',at=os.path.relpath(p,qt)+':'+str(line),strs=strs))
C={}
for p in walk(os.path.join(cr,'src-tauri','src'),('.rs',)):
    t=open(p,errors='ignore').read()
    for m in re.finditer(r'(?:sources::)?Source\s*\{\s*id:\s*"([^"]+)"',t):
        seg=t[m.start():m.start()+3000]
        end=seg.find('});'); seg=seg[:end if end>0 else 1500]
        pub=re.search(r'publisher:\s*"((?:[^"\\]|\\.)*)"',seg)
        acc=re.search(r'Access::(\w+)',seg)
        key=re.search(r'key_name:\s*"([^"]*)"',seg)
        line=t[:m.start()].count('\n')+1
        C.setdefault(m.group(1),[]).append(dict(pub=pub.group(1) if pub else '',acc=acc.group(1) if acc else 'Keyless',key=key.group(1) if key else '',at=os.path.relpath(p,cr)+':'+str(line)))
json.dump(dict(Q=Q,C=C),open(sys.argv[3],'w'),indent=1)
print(len(Q),len(C))
qs,cs=set(Q),set(C)
print('MISSING IN CROSS:'); [print(' ',k,'|',Q[k][0]['pub'],'|',Q[k][0]['acc'],'|',Q[k][0]['at']) for k in sorted(qs-cs)]
print('ONLY IN CROSS:'); [print(' ',k,'|',C[k][0]['pub'],'|',C[k][0]['at']) for k in sorted(cs-qs)]
