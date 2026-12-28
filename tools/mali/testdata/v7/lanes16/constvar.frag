precision mediump float; varying mediump vec4 v; varying highp vec4 h; uniform mediump vec4 u; uniform int n;
void main() { mediump vec2 t = vec2(0.3, 0.7); highp vec4 c = h; c.xz = t; gl_FragColor = c; }
