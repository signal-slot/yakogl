precision mediump float;
varying highp vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(normalize(refract(v_h.xyz, ua.xyz, ub.w)), 0.5); }
