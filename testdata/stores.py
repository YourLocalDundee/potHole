import json,re,math,difflib,csv
import os; os.chdir(os.path.dirname(os.path.abspath(__file__)))  # paths below are next to this file
R=[r for r in json.load(open('roster_all.json'))]
def hav(a,b,c,d):
    R_=3958.8; p1,p2=math.radians(a),math.radians(c); dp=p2-p1; dl=math.radians(d-b)
    x=math.sin(dp/2)**2+math.cos(p1)*math.cos(p2)*math.sin(dl/2)**2; return 2*R_*math.asin(math.sqrt(x))
AB={'east':'e','west':'w','north':'n','south':'s','boulevard':'blvd','highway':'hwy','street':'st','avenue':'ave','road':'rd','drive':'dr','lane':'ln','us':'hwy','ok':'hwy','suite':'ste'}
def naddr(a):
    a=(a or '').lower()
    for ch in '.,-#&': a=a.replace(ch,' ')
    t=[AB.get(w,w) for w in a.split()]
    t=[w for w in t if w not in ('ste',)]
    return ' '.join(t)
def num(a):
    m=re.match(r'\s*(\d+)',a or ''); return m.group(1) if m else None
def ph(p): return re.sub(r'\D','',p or '')[-10:]
GEN={'dispensary','cannabis','llc','co','company','the','medical','marijuana','i','-','miami','dewey','jay','vinita','grove','bartlesville','bartleville','nowata','afton','wyandotte','drive','thru','now','open!','open','of'}
def core(n):
    n=re.sub(r'[^a-z0-9 ]',' ',(n or '').lower())
    return ' '.join(w for w in n.split() if w not in GEN)
def namesim(a,b): return difflib.SequenceMatcher(None,core(a),core(b)).ratio()
ST={'OK':'Oklahoma','MO':'Missouri','AR':'Arkansas','KS':'Kansas'}
for r in R: r['state_norm']=ST.get(r['state'],r['state'])
W=[r for r in R if r['src']=='weedmaps']; L=[r for r in R if r['src']=='leafly']
match={}
for w in W:
    best=None
    for l in L:
        d=hav(w['lat'],w['lon'],l['lat'],l['lon'])
        same_num = num(w['address']) and num(w['address'])==num(l['address'])
        same_city = (w['city'] or '').lower()==(l['city'] or '').lower()
        st_sim=difflib.SequenceMatcher(None,naddr(w['address']),naddr(l['address'])).ratio()
        same_ph = ph(w['phone']) and ph(w['phone'])==ph(l['phone'])
        if (same_num and same_city and st_sim>0.6) or same_ph:
            best=(l,d,same_ph,st_sim); break
    if best: match[w['src_id']]=best
stores=[]; used=set()
for w in W:
    s=dict(store_key=f"wm:{w['slug']}",weedmaps_slug=w['slug'],weedmaps_name=w['name'],leafly_slug='',leafly_name='',address=w['address'],city=w['city'],state=w['state_norm'],zip=w['zip'],lat=w['lat'],lon=w['lon'],phone=w['phone'],wm_menu_items=w['menu_items'],flags=[])
    if w['state']!=w['state_norm']: pass
    if w['src_id'] in match:
        l,d,sp,ss=match[w['src_id']]; used.add(l['src_id'])
        s['leafly_slug']=l['slug']; s['leafly_name']=l['name']
        if namesim(w['name'],l['name'])<0.6: s['flags'].append('same address, different name on Weedmaps vs Leafly')
        if d>0.5: s['flags'].append(f'Leafly pin is {d:.1f} mi from Weedmaps pin')
    if w['state']=='OK': s['flags'].append('Weedmaps state written as "OK" instead of "Oklahoma"')
    s.update(in_test1=w['in_test1'],in_test1_ok_only=w['in_test1_ok'],in_test2=w['in_test2'],mi_from_miami=w['mi_from_miami'])
    stores.append(s)
for l in L:
    if l['src_id'] in used: continue
    s=dict(store_key=f"lf:{l['slug']}",weedmaps_slug='',weedmaps_name='',leafly_slug=l['slug'],leafly_name=l['name'],address=l['address'],city=l['city'],state=l['state_norm'],zip=l['zip'],lat=l['lat'],lon=l['lon'],phone=l['phone'],wm_menu_items=None,flags=[],in_test1=l['in_test1'],in_test1_ok_only=l['in_test1_ok'],in_test2=l['in_test2'],mi_from_miami=l['mi_from_miami'])
    stores.append(s)
# address says OK but pin outside OK
from shapely.geometry import shape, Point
import shapefile
r=shapefile.Reader('st/cb_2023_us_state_500k.shp')
OKP=[shape(sh.__geo_interface__) for sh,rec in zip(r.shapes(),r.records()) if rec['STUSPS']=='OK'][0]
for s in stores:
    inside=OKP.contains(Point(s['lon'],s['lat']))
    if s['state']=='Oklahoma' and not inside: s['flags'].append('address says Oklahoma but map pin is outside Oklahoma')
# same-address different-name inside leafly-only vs weedmaps by address only (missed due to bad pin)
for s in stores:
    if s['store_key'].startswith('lf:'):
        for w in stores:
            if w['store_key'].startswith('wm:') and num(w['address']) and num(w['address'])==num(s['address']) and (w['city'] or '').lower()==(s['city'] or '').lower() and difflib.SequenceMatcher(None,naddr(w['address']),naddr(s['address'])).ratio()>0.6:
                s['flags'].append(f"same street address as Weedmaps store {w['weedmaps_name']}")
json.dump(stores,open('stores_merged.json','w'))
keep=[s for s in stores if s['in_test1'] or s['in_test2'] or any('outside Oklahoma' in f for f in s['flags']) and s['mi_from_miami']<20]
print(len(stores),len(keep), 'test1',sum(s['in_test1'] for s in keep),'test1_ok',sum(s['in_test1_ok_only'] for s in keep),'test2',sum(s['in_test2'] for s in keep))
for s in keep:
    if s['flags']: print(s['weedmaps_name'] or s['leafly_name'],'|',s['leafly_name'],'|',s['address'],s['city'],'|',s['flags'])
