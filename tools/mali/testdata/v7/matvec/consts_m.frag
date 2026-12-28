precision mediump float;
varying vec4 v;
uniform mat4 k;
uniform mat3 n;
void main() {
    vec3 up = n * vec3(0.0, 1.0, 0.0);
    gl_FragColor = k * vec4(1.0, 0.5, 0.25, 1.0) * v + vec4(up, 0.0);
}
