precision highp float;
varying vec4 v;
uniform mat3 n;
vec3 f(vec2 t) { return t.xyx + vec3(0.25, 4.0, 7.0) * n; }
void main() {
    gl_FragColor = vec4(f(vec3(0.25, 4.0, 7.0).xy), 1.0);
}
