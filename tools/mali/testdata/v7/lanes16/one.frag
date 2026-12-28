precision mediump float; varying mediump vec4 v; varying highp vec4 h; uniform mediump vec4 u; uniform int n;
void main() { mediump float t = v.x * 2.0; gl_FragColor = vec4(1.0); gl_FragColor.x = t; }
