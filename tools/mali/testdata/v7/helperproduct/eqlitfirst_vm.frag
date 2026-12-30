precision highp float;
varying vec4 v;
uniform mat3 n;
vec3 f(vec3 t) { return vec3(0.25, 4.0, 7.0) * n + t; }
void main() {
    gl_FragColor = vec4(f(vec3(0.25, 4.0, 7.0).zxy), 1.0);
}
