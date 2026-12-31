precision mediump float;
varying vec4 v; uniform vec4 ua[3]; uniform vec3 u3[3]; uniform vec2 u2[3]; uniform float u1[3]; uniform int n; uniform sampler2D s; uniform samplerCube c;
void main() {
gl_FragColor = v;
if (texture2D(s, ua[n].zy).x > texture2D(s, ua[n].xw).y) gl_FragColor = v.yxzw;
}
