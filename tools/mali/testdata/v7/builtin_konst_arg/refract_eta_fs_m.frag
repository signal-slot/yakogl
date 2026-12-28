precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(refract(normalize(v_h.xyz), ua.xyz, 1.0 / 1.33), 1.0); }
