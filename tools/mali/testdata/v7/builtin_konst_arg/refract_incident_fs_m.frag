precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(refract(vec3(0.6, 0.8, 0.0), ua.xyz, v_h.x), 1.0); }
