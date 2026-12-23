#ifdef GL_ES
precision highp float;
#endif
varying vec2 v;uniform sampler2D T;uniform float t,b,g;uniform vec2 L;uniform vec4 V;
float blob(vec2 p,vec2 c,vec2 r){return 1.-smoothstep(.45,1.,length((p-c)/r));}
void main(){vec2 S=vec2(888.,608.),p=V.xy+v*V.zw,q=p;
 float h=blob(p,vec2(425.,165.),vec2(215.,200.));
 float a=(sin(t*.55)*.028+sin(t*.23)*.015+L.x*.05)*h;vec2 n=vec2(428.,295.),d=q-n;
 q=n+mat2(cos(a),-sin(a),sin(a),cos(a))*d;
 q-=vec2(L.x*7.+sin(t*.41)*1.8,L.y*4.5+sin(t*1.35)*1.5)*h;
 q.y+=sin(t*1.35)*3.2*blob(p,vec2(440.,390.),vec2(260.,190.));
 q.x+=sin(t*1.32-p.y*.021)*9.*blob(p,vec2(705.,385.),vec2(240.,240.))
     +sin(t*1.18+p.y*.018)*2.6*blob(p,vec2(680.,470.),vec2(160.,150.))
     +sin(t*1.15-p.y*.03)*5.*blob(p,vec2(80.,535.),vec2(140.,130.));
 q.y+=sin(t*2.0+p.x*.036)*2.4*(blob(p,vec2(292.,160.),vec2(78.,90.))+blob(p,vec2(578.,128.),vec2(78.,90.)));
 q.x+=sin(t*.9)*1.4*blob(p,vec2(440.,480.),vec2(230.,150.));
 float glow=0.;
 for(int i=0;i<2;i++){vec2 c=i==0?vec2(378.,199.):vec2(462.,180.);
  float co=.973,si=.23;vec2 o=q-c,e=vec2(co*o.x-si*o.y,si*o.x+co*o.y);
  float wx=1.-smoothstep(17.,27.,abs(e.x));float iris=blob(q,c+vec2(1.,0.),vec2(13.,10.));
  e-=L*vec2(3.2,1.8)*iris*(1.-b);
  float top=-24.,lash=-9.,line=6.,l=mix(lash,line,b*wx),y=e.y;
  if(y>top&&y<line)y=y<l?top+(y-top)*(lash-top)/(l-top):lash+(y-l)*(line-lash)/max(line-l,.01);
  e.y=mix(e.y,y,step(.001,wx));
  q=c+vec2(co*e.x+si*e.y,-si*e.x+co*e.y);
  glow+=blob(p,c,vec2(20.,13.))*(1.-b);}
 vec2 in_=step(vec2(0.),q)*step(q,S);
 vec4 col=texture2D(T,q/S)*in_.x*in_.y;
 float edge=col.a*(1.-texture2D(T,(q-vec2(5.,3.))/S).a);
 float shimmer=.55+.18*sin(t*1.3+p.y*.03);
 col.rgb+=vec3(.96,.74,.82)*edge*shimmer;
 col.rgb+=vec3(.9,.08,.12)*glow*col.a*(.12+.08*sin(t*1.6)+g*.55);
 /* latar: cahaya lembut dan benang tipis, lalu memudar ke warna permukaan */
 vec3 base=vec3(.0745,.0627,.0784);
 float fade=(1.-smoothstep(.62,1.,v.y))*smoothstep(0.,.16,v.y);
 float light=1.-smoothstep(0.,.75,length((v-vec2(.42,.30))*vec2(1.,1.15)));
 vec3 bg=mix(base,vec3(.34,.16,.24),light*fade);
 for(int i=0;i<3;i++){float n=float(i);
  float y=.14+n*.21+sin(v.x*(4.2+n)+t*(.35+n*.12)+n*2.1)*.055;
  float line=1.-smoothstep(.0008,.0042,abs(v.y-y));
  float run=smoothstep(.93,1.,sin(v.x*3.1-t*(.7+n*.2)+n*1.7));
  bg+=vec3(.9,.55,.68)*line*(.09+run*.6)*fade;}
 col*=(1.-smoothstep(.8,1.,v.y))*(1.-smoothstep(480.,607.,p.y));
 gl_FragColor=vec4(col.rgb+bg*(1.-col.a),1.);}
