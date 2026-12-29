precision mediump float;
varying highp vec4 v_h;
uniform vec4 ua, ub;
void main() { float x = refract(v_h.xyz, ua.xyz, ub.w).y; gl_FragColor = vec4(x); }
