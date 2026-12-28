precision mediump float; varying mediump vec4 v; varying highp vec4 h; uniform mediump vec4 u; uniform int n;
void main() { mediump float t; t = v.x; highp vec2 c = h.xy; c.y = t; gl_FragColor = c.xyxy; }
