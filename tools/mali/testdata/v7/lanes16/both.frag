precision mediump float; varying mediump vec4 v; varying highp vec4 h; uniform mediump vec4 u; uniform int n;
void main() { mediump vec3 t = v.xyz * 2.0; highp vec4 c = h; c.xyz = t; gl_FragColor = c * t.zzzz; }
