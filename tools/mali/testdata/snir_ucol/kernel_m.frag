precision mediump float;
varying vec4 v;
uniform mat3 k;
void main() {
    float s = 0.0;
    for (int y = 0; y < 3; y++) {
        for (int x = 0; x < 3; x++) s += sin(v.x * float(x) + v.y * float(y)) * k[y][x];
    }
    gl_FragColor = vec4(s);
}
