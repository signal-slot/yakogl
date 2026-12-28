precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = smoothstep(vec4(0.2), vec4(0.7), v_h.wzyx); }
