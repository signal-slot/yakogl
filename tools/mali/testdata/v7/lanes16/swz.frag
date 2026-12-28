precision mediump float; varying mediump vec4 v; varying highp vec4 h; uniform mediump vec4 u; uniform int n;
void main() { mediump vec4 t = v * 2.0; highp vec4 c = h; c.yw = t.zx; c.x = t.w; gl_FragColor = c; }
