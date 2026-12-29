precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua;
void main() { gl_FragColor = vec4(asin(inversesqrt(v_h.xy)), atan(sqrt(v_h.zw))); }
