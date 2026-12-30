precision mediump float;
varying vec4 v;
vec2 g = mat2(cos(0.5), sin(0.5), -sin(0.5), cos(0.5)) * vec2(1.0, 2.0);
float s = (mat2(0.8, 0.6, -0.6, 0.8) * vec2(1.0, 2.0)).x;
mat2 r = mat2(cos(0.5), sin(0.5), -sin(0.5), cos(0.5));
void main() {
    gl_FragColor = vec4(v.xy * g, v.z * s, v.w) + vec4(r * v.xy, 0.0, 0.0);
}
