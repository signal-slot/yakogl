precision highp float;
varying highp vec4 v_h;
void main() {
    float g = 0.25;
    for (int i = 0; i < 1; i++) {
        if (v_h.x > 1.75) { discard; }
        for (int j = 0; j < 3; j++) { g = g + 2.0; }
    }
    gl_FragColor = vec4(g);
}
