precision mediump float; varying mediump vec4 v; varying highp vec4 h; uniform mediump vec4 u; uniform int n;
mediump float f(mediump float x) { mediump float y = x * 2.0; return y; }
void main() { highp vec4 c = h; c.x = f(v.y); gl_FragColor = c; }
