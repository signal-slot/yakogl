precision mediump float; varying mediump vec4 v; varying highp vec4 h; uniform mediump vec4 u; uniform int n;
void main() { mediump vec2 t = v.xy * 2.0; highp vec4 c = h; c.xy = t; gl_FragColor = c; }
