precision mediump float;
varying vec4 v;
struct S { float a; };
void main() {
    float k = length(mat2(0.8, 0.6, -0.6, 0.8) * vec2(1.0, 2.0));
    S s = S(length(mat2(0.5 + 0.3, 0.6, -0.6, 0.4 * 2.0) * vec2(1.0, 2.0)));
    gl_FragColor = vec4(v.xy * k, v.zw * s.a);
}
