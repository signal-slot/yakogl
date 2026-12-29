precision mediump float;
varying highp vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(step(v_h.xyz.x, v_h.xyz.x + ua.x)); }
