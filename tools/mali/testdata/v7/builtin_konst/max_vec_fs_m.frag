precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(max(v_h.xyz, vec3(0.25)), dot(v_h.xyz, vec3(0.3))); }
