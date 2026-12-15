// Shaders da esfera do JARVIS: mascote preto fosco ↔ vidro líquido preto com reflexos brancos.
// Ruído simplex 3D: Ashima Arts / Ian McEwan (licença MIT) — ver docs/LICENCAS.md.

const NOISE = /* glsl */ `
vec3 mod289(vec3 x){return x-floor(x*(1.0/289.0))*289.0;}
vec4 mod289(vec4 x){return x-floor(x*(1.0/289.0))*289.0;}
vec4 permute(vec4 x){return mod289(((x*34.0)+10.0)*x);}
vec4 taylorInvSqrt(vec4 r){return 1.79284291400159-0.85373472095314*r;}
float snoise(vec3 v){
  const vec2 C=vec2(1.0/6.0,1.0/3.0);
  const vec4 D=vec4(0.0,0.5,1.0,2.0);
  vec3 i=floor(v+dot(v,C.yyy));
  vec3 x0=v-i+dot(i,C.xxx);
  vec3 g=step(x0.yzx,x0.xyz);
  vec3 l=1.0-g;
  vec3 i1=min(g.xyz,l.zxy);
  vec3 i2=max(g.xyz,l.zxy);
  vec3 x1=x0-i1+C.xxx;
  vec3 x2=x0-i2+C.yyy;
  vec3 x3=x0-D.yyy;
  i=mod289(i);
  vec4 p=permute(permute(permute(i.z+vec4(0.0,i1.z,i2.z,1.0))+i.y+vec4(0.0,i1.y,i2.y,1.0))+i.x+vec4(0.0,i1.x,i2.x,1.0));
  float n_=0.142857142857;
  vec3 ns=n_*D.wyz-D.xzx;
  vec4 j=p-49.0*floor(p*ns.z*ns.z);
  vec4 x_=floor(j*ns.z);
  vec4 y_=floor(j-7.0*x_);
  vec4 x=x_*ns.x+ns.yyyy;
  vec4 y=y_*ns.x+ns.yyyy;
  vec4 h=1.0-abs(x)-abs(y);
  vec4 b0=vec4(x.xy,y.xy);
  vec4 b1=vec4(x.zw,y.zw);
  vec4 s0=floor(b0)*2.0+1.0;
  vec4 s1=floor(b1)*2.0+1.0;
  vec4 sh=-step(h,vec4(0.0));
  vec4 a0=b0.xzyw+s0.xzyw*sh.xxyy;
  vec4 a1=b1.xzyw+s1.xzyw*sh.zzww;
  vec3 p0=vec3(a0.xy,h.x);
  vec3 p1=vec3(a0.zw,h.y);
  vec3 p2=vec3(a1.xy,h.z);
  vec3 p3=vec3(a1.zw,h.w);
  vec4 norm=taylorInvSqrt(vec4(dot(p0,p0),dot(p1,p1),dot(p2,p2),dot(p3,p3)));
  p0*=norm.x;p1*=norm.y;p2*=norm.z;p3*=norm.w;
  vec4 m=max(0.5-vec4(dot(x0,x0),dot(x1,x1),dot(x2,x2),dot(x3,x3)),0.0);
  m=m*m;
  return 105.0*dot(m*m,vec4(dot(p0,x0),dot(p1,x1),dot(p2,x2),dot(p3,x3)));
}`;

export const vertexShader = /* glsl */ `
${NOISE}
uniform float uTime;
uniform float uLevel;
uniform float uGlass;
varying vec3 vNormal;
varying vec3 vView;
varying vec3 vPos;
void main(){
  // Deformação orgânica limitada a ±4% do raio, só na forma ativa.
  float n = snoise(normal * 1.6 + vec3(0.0, uTime * 0.35, 0.0));
  float amp = uGlass * (0.008 + 0.032 * uLevel);
  vec3 p = position + normal * n * amp;
  vec4 mv = modelViewMatrix * vec4(p, 1.0);
  vNormal = normalize(normalMatrix * normal);
  vView = normalize(-mv.xyz);
  vPos = position;
  gl_Position = projectionMatrix * mv;
}`;

export const fragmentShader = /* glsl */ `
${NOISE}
uniform float uTime;
uniform float uFlow;
uniform float uLevel;
uniform float uGlass;
varying vec3 vNormal;
varying vec3 vView;
varying vec3 vPos;
void main(){
  vec3 n = normalize(vNormal);
  vec3 v = normalize(vView);
  vec3 l = normalize(vec3(-0.55, 0.7, 0.6));
  float ndv = max(dot(n, v), 0.0);
  float fres = pow(1.0 - ndv, 3.0);

  // Mascote: preto fosco com leve volume e contorno suave.
  float diff = max(dot(n, l), 0.0);
  vec3 matte = vec3(0.031) + vec3(0.05) * diff + vec3(0.22) * fres;
  float specM = pow(max(dot(reflect(-l, n), v), 0.0), 24.0) * 0.18;
  matte += vec3(specM);

  // Vidro líquido: contorno luminoso, reflexos internos largos e fluidos, brilho especular.
  vec3 q = vPos * 0.85 + vec3(uFlow * 0.5, -uFlow * 0.35, uFlow * 0.2);
  float s1 = snoise(q);
  float s2 = snoise(q * 1.7 + 4.0);
  float w1 = 0.10 + 0.06 * uLevel;
  float band1 = exp(-pow((s1 - 0.12) / w1, 2.0));
  float band2 = exp(-pow((s2 + 0.25) / 0.07, 2.0));
  float core = exp(-pow((s1 - 0.12) / (w1 * 0.25), 2.0));
  float inner = smoothstep(0.05, 0.75, ndv) * (1.0 - smoothstep(0.92, 1.0, ndv) * 0.5);
  float streaks = (band1 * 0.32 + core * 0.38 + band2 * 0.18) * inner * (0.6 + 0.6 * uLevel);
  float rim = pow(1.0 - ndv, 2.4) * 0.95;
  // Luz refratada no lado oposto à fonte, como em uma esfera de vidro escuro.
  float caustic = pow(max(dot(n, -l), 0.0), 3.0) * (1.0 - ndv) * 0.35;
  float spec = pow(max(dot(reflect(-l, n), v), 0.0), 80.0) * 0.95;
  vec3 glass = vec3(0.014) + vec3(streaks) + vec3(rim) + vec3(caustic) + vec3(spec);

  vec3 col = mix(matte, glass, uGlass);
  gl_FragColor = vec4(min(col, vec3(1.0)), 1.0);
}`;
