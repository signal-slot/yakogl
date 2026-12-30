precision mediump float;
varying vec4 v;
const vec3 k = mat3(0.8, 0.6, 0.0, -0.6, 0.8, 0.0, 0.0, 0.0, 1.0) * vec3(1.0, 2.0, 3.0);
const float s = dot(mat2(0.8, 0.6, -0.6, 0.8) * vec2(1.0, 2.0), vec2(1.0));
void main() {
    gl_FragColor = vec4(v.xyz * k, v.w * s);
}
