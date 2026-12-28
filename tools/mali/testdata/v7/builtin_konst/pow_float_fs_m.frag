precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(pow(clamp(1.0 - v_h.x, 0.0, 1.0), 5.0)); }
