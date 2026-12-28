precision mediump float;
varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
uniform sampler2D tex;
uniform vec3 shift; /* hue added, saturation and value scaled */

/* the hue in sixths of the circle, by which channel is the largest */
vec3 to_hsv(vec3 c) {
    float top = max(c.r, max(c.g, c.b));
    float span = top - min(c.r, min(c.g, c.b));
    float hue = 0.0;
    if (span > 0.0) {
        if (top == c.r) hue = mod((c.g - c.b) / span, 6.0);
        else if (top == c.g) hue = 2.0 + (c.b - c.r) / span;
        else hue = 4.0 + (c.r - c.g) / span;
    }
    return vec3(hue, top > 0.0 ? span / top : 0.0, top);
}

vec3 to_rgb(vec3 c) {
    vec3 ramp = vec3(abs(c.x - 3.0) - 1.0, 2.0 - abs(c.x - 2.0), 2.0 - abs(c.x - 4.0));
    return c.z * mix(vec3(1.0), clamp(ramp, 0.0, 1.0), c.y);
}

void main() {
    vec4 t = texture2D(tex, v_uv);
    vec3 h = to_hsv(t.rgb);
    h.x = mod(h.x + shift.x, 6.0);
    h.yz *= shift.yz;
    gl_FragColor = vec4(to_rgb(h), t.a);
}
