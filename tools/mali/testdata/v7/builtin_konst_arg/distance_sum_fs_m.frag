precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(distance(v_h.xyz + vec3(0.5, 0.25, 0.0), vec3(1.0, 2.0, 3.0))); }
