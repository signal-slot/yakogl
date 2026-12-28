precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(pow(v_h.xyz, vec3(1.0 / 2.2)), 1.0); }
