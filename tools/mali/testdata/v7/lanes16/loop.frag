precision mediump float; varying mediump vec4 v; varying highp vec4 h; uniform mediump vec4 u; uniform int n;
void main() { mediump float t = 0.0; highp vec4 c = h; for (int i = 0; i < 3; i++) { t += v.x; c.x = t; c = c * h; } gl_FragColor = c; }
