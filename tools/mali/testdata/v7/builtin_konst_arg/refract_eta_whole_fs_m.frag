precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(refract(v_h.xyz + 1.0, ua.xyz, 0.5), 1.0); }
