precision mediump float;
varying vec3 v_view;
varying vec2 v_uv;
uniform sampler2D u_height;
uniform sampler2D u_albedo;
uniform float u_scale;
const int SAMPLES = 10;
void main() {
    vec3 ray = normalize(v_view);
    vec2 slide = ray.xy * (u_scale / max(ray.z, 0.1));
    vec2 found = v_uv - slide;
    for (int k = 0; k < SAMPLES; k++) {
        float depth = float(k) / float(SAMPLES);
        vec2 at = v_uv - slide * depth;
        if (1.0 - texture2D(u_height, at).r <= depth) {
            found = at;
            break;
        }
    }
    vec2 far = abs(found - 0.5);
    if (max(far.x, far.y) > 0.5) discard;
    gl_FragColor = texture2D(u_albedo, found);
}
