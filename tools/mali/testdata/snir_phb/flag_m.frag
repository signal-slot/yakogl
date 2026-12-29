precision mediump float;
varying vec4 v;
uniform float e;
void main() {
    int hit = 0;
    float d = v.x;
    for (int i = 0; i < 40; i++) {
        d = d * 0.9 + sin(d);
        if (d < e) { hit = 1; break; }
    }
    gl_FragColor = hit == 1 ? vec4(d) : v * float(hit + 2);
}
