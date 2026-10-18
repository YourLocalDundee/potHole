import json,re,math,difflib
import os; os.chdir(os.path.dirname(os.path.abspath(__file__)))  # paths below are next to this file
R=[r for r in json.load(open('roster_all.json')) if r['in_test1'] or r['in_test2'] or 'Evergreen Wellness - Miami'==r['name']]
def hav(a,b,c,d):
    R_=3958.8; p1,p2=math.radians(a),math.radians(c); dp=p2-p1; dl=math.radians(d-b)
    x=math.sin(dp/2)**2+math.cos(p1)*math.cos(p2)*math.sin(dl/2)**2; return 2*R_*math.asin(math.sqrt(x))
AB={'east':'e','west':'w','north':'n','south':'s','boulevard':'blvd','highway':'hwy','street':'st','avenue':'ave','road':'rd','drive':'dr','lane':'ln','us':'hwy','ok':'hwy','suite':'ste'}
def naddr(a):
    a=(a or '').lower().replace('.',' ').replace(',',' ').replace('-',' ').replace('#',' ')
    t=[AB.get(w,w) for w in a.split()]
    return ' '.join(t)
def num(a):
    m=re.match(r'\s*(\d+)',a or ''); return m.group(1) if m else None
def ph(p): return re.sub(r'\D','',p or '')[-10:]
W=[r for r in R if r['src']=='weedmaps']; L=[r for r in R if r['src']=='leafly']
pairs=[]
for w in W:
    for l in L:
        d=hav(w['lat'],w['lon'],l['lat'],l['lon'])
        same_num = num(w['address']) and num(w['address'])==num(l['address'])
        same_ph = ph(w['phone']) and ph(w['phone'])==ph(l['phone'])
        ns=difflib.SequenceMatcher(None,w['name'].lower(),l['name'].lower()).ratio()
        if same_ph or (same_num and d<1.0) or (d<0.1 and ns>0.5):
            pairs.append((w['name'],l['name'],w['address'],l['address'],round(d,3),same_num,same_ph,round(ns,2)))
for p in pairs: print(p)
print(len(pairs))
