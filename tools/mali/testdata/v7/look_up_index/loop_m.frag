precision mediump float;
varying vec4 v; uniform vec4 ua[3]; uniform vec3 u3[3]; uniform vec2 u2[3]; uniform float u1[3]; uniform int n; uniform sampler2D s; uniform samplerCube c;
void main() {
gl_FragColor = v;
for (int i = 0; i < 4; i++) { if (v.x * float(i) > texture2D(s, ua[n].zy).x) break; gl_FragColor += v.yxzw; }
}
