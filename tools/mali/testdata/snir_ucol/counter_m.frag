precision mediump float;
varying vec4 v;
uniform mat3 k;
void main() {
    vec3 s = vec3(0.0);
    for (int y = 0; y < 3; y++) s += k[y] * v.w;
    gl_FragColor = vec4(s, 1.0);
}
