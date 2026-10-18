import json, math, re
from shapely.geometry import shape, Point
import os; os.chdir(os.path.dirname(os.path.abspath(__file__)))  # paths below are next to this file
A={f['properties']['name']:shape(f['geometry']) for f in json.load(open('test_areas.geojson'))['features']}
circle=A['test1_miami_15mi']; circle_ok=A['test1_miami_15mi_ok_only']; strip=A['test2_ks_mo_strip_30mi']
def hav(a,b,c,d):
    R=3958.8; p1,p2=math.radians(a),math.radians(c); dp=p2-p1; dl=math.radians(d-b)
    x=math.sin(dp/2)**2+math.cos(p1)*math.cos(p2)*math.sin(dl/2)**2; return 2*R*math.asin(math.sqrt(x))
rows=[]
wm=[]
for p in (1,2): wm+=json.load(open(f'raw/wm/listings_p{p}.json'))['data']['listings']
for l in wm:
    rows.append(dict(src='weedmaps',src_id=l['id'],slug=l['slug'],name=l['name'],address=l['address'],city=l['city'],state=l['state'],zip=l['zip_code'],lat=l['latitude'],lon=l['longitude'],license=l['license_type'],menu_items=l['menu_items_count'],phone=l.get('phone_number')))
lf=json.load(open('raw/leafly/stores.json'))
for s in lf.values():
    a=s['address']
    rows.append(dict(src='leafly',src_id=s['id'],slug=s['slug'],name=s['name'],address=(a.get('address1') or '')+(' '+a['address2'] if a.get('address2') else ''),city=a.get('city'),state=a.get('state'),zip=a.get('zip'),lat=a.get('lat'),lon=a.get('lon'),license=s.get('mainTag'),menu_items=None if not s.get('hasMenuItems') else 'yes',phone=s.get('phone')))
for r in rows:
    pt=Point(r['lon'],r['lat'])
    r['mi_from_miami']=round(hav(36.874698,-94.876392,r['lat'],r['lon']),2)
    r['in_test1']=circle.contains(pt); r['in_test1_ok']=circle_ok.contains(pt); r['in_test2']=strip.contains(pt)
json.dump(rows,open('roster_all.json','w'))
import collections
for src in ('weedmaps','leafly'):
    R=[r for r in rows if r['src']==src]
    print(src,'total',len(R),'test1',sum(r['in_test1'] for r in R),'test1_ok',sum(r['in_test1_ok'] for r in R),'test2',sum(r['in_test2'] for r in R))
    print('  test1 out of OK:',[(r['name'],r['state']) for r in R if r['in_test1'] and not r['in_test1_ok']])
    print('  states:',collections.Counter(r['state'] for r in R))
