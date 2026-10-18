import shapefile, json
from shapely.geometry import shape, Point, mapping
from shapely.ops import transform, substring, linemerge, unary_union
from pyproj import Transformer
import os; os.chdir(os.path.dirname(os.path.abspath(__file__)))  # paths below are next to this file
MI=1609.344
r=shapefile.Reader('st/cb_2023_us_state_500k.shp')
geo={rec['STUSPS']:shape(s.__geo_interface__) for s,rec in zip(r.shapes(),r.records()) if rec['STUSPS'] in ('OK','KS','MO','AR')}
fw=Transformer.from_crs(4326,32615,always_xy=True).transform
bk=Transformer.from_crs(32615,4326,always_xy=True).transform
g={k:transform(fw,v) for k,v in geo.items()}
ok=g['OK']
okb=ok.boundary
def lm(x):
    return x if x.geom_type=='LineString' else linemerge(x)
ks_line=lm(okb.intersection(g['KS'].buffer(300)))
mo_line=lm(okb.intersection(g['MO'].buffer(300)))
print('KS line len mi', ks_line.length/MI, ks_line.geom_type)
print('MO line len mi', mo_line.length/MI, mo_line.geom_type)
# tri-state point: KS line end nearest MO polygon
ends=[Point(ks_line.coords[0]),Point(ks_line.coords[-1])]
tri=min(ends,key=lambda p:p.distance(g['MO']))
if tri.equals(ends[1]): ks_line=substring(ks_line,ks_line.length,0)  # orient from tri-state westward
ks_seg=substring(ks_line,0,75*MI)
west_end=transform(bk,Point(ks_seg.coords[-1]))
print('tri-state', transform(bk,tri), 'KS seg west end', west_end)
mo_ends=[transform(bk,Point(c)) for c in (mo_line.coords[0],mo_line.coords[-1])]
print('MO line ends', mo_ends)
strip=ok.intersection(unary_union([ks_seg,mo_line]).buffer(30*MI,resolution=64))
miami=Point(fw(-94.876392,36.874698))
circle=miami.buffer(15*MI,resolution=128)
print('strip area sq mi', strip.area/MI**2, 'circle area', circle.area/MI**2, 'circle outside OK', circle.difference(ok).area/MI**2)
b=transform(bk,strip).bounds; print('strip bounds lon/lat', b)
out={'type':'FeatureCollection','features':[
 {'type':'Feature','properties':{'name':'test1_miami_15mi','center':[-94.876392,36.874698],'radius_mi':15},'geometry':mapping(transform(bk,circle))},
 {'type':'Feature','properties':{'name':'test1_miami_15mi_ok_only'},'geometry':mapping(transform(bk,circle.intersection(ok)))},
 {'type':'Feature','properties':{'name':'test2_ks_mo_strip_30mi','ks_line_west_mi':75,'buffer_mi':30},'geometry':mapping(transform(bk,strip))},
 {'type':'Feature','properties':{'name':'ks_segment'},'geometry':mapping(transform(bk,ks_seg))},
 {'type':'Feature','properties':{'name':'mo_line'},'geometry':mapping(transform(bk,mo_line))}]}
json.dump(out,open('test_areas.geojson','w'))
