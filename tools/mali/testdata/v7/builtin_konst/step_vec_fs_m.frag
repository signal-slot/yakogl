precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(step(vec3(0.5), v_h.xyz), 1.0); }
