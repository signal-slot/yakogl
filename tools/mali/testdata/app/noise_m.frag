precision mediump float;
varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
uniform float time;

/* a number in [0, 1) for each corner of the lattice */
float corner(vec2 c) {
    return fract(97.31 * sin(c.x * 12.7 + c.y * 41.9));
}

float smooth_noise(vec2 p) {
    vec2 c = floor(p);
    vec2 w = smoothstep(0.0, 1.0, p - c);
    float low = mix(corner(c), corner(c + vec2(1.0, 0.0)), w.x);
    float high = mix(corner(c + vec2(0.0, 1.0)), corner(c + vec2(1.0)), w.x);
    return mix(low, high, w.y);
}

float layers(vec2 p) {
    float sum = 0.0;
    float share = 0.5;
    mat2 turn = mat2(1.6, 1.2, -1.2, 1.6);
    for (int i = 0; i < 5; i++) {
        sum += share * smooth_noise(p);
        p = turn * p;
        share *= 0.5;
    }
    return sum;
}

void main() {
    float f = layers(v_uv * 5.0 + time);
    gl_FragColor = vec4(mix(vec3(0.1, 0.25, 0.4), vec3(1.0, 0.85, 0.6), f), 1.0);
}
