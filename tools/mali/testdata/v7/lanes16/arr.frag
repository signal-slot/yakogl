precision mediump float; varying mediump vec4 v; varying highp vec4 h; uniform mediump vec4 u; uniform int n;
void main() { mediump vec2 t[2]; t[0] = v.xy; t[1] = v.zw * v.x; highp vec4 c = h; c.xy = t[1]; c.zw = t[0]; gl_FragColor = c; }
