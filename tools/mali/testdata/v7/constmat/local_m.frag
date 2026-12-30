precision mediump float;
varying vec4 v;

void main() {
    const vec2 k = mat2(0.8, 0.6, -0.6, 0.8) * vec2(1.0, 2.0);
    const float s = (mat2(0.8, 0.6, -0.6, 0.8) * vec2(1.0, 2.0)).x;
    gl_FragColor = vec4(v.xy * k, v.z * s, v.w);
}
