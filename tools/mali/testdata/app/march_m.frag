precision mediump float;
varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
uniform float time;
uniform vec2 size;

/* a ball on a floor beside an upright pillar */
float scene(vec3 p) {
    float ball = distance(p, vec3(0.0, 0.75, 0.0)) - 0.75;
    float pillar = max(length(p.xz - vec2(1.8, 0.3)) - 0.3, p.y - 1.5);
    return min(p.y, min(ball, pillar));
}

vec3 slope(vec3 p) {
    float here = scene(p);
    const float h = 0.002;
    return normalize(vec3(scene(p + vec3(h, 0.0, 0.0)), scene(p + vec3(0.0, h, 0.0)), scene(p + vec3(0.0, 0.0, h))) - here);
}

/* the distance along the ray, negative when it leaves the scene */
float trace(vec3 eye, vec3 dir) {
    float far = 0.0;
    for (int i = 0; i < 48; i++) {
        float near = scene(eye + dir * far);
        if (near < 0.002) return far;
        far += near;
        if (far > 25.0) break;
    }
    return -1.0;
}

void main() {
    vec2 at = gl_FragCoord.xy / size.y - vec2(0.5 * size.x / size.y, 0.5);
    vec3 eye = vec3(4.0 * sin(time), 1.6, 4.0 * cos(time));
    vec3 ahead = normalize(vec3(0.0, 0.6, 0.0) - eye);
    vec3 side = normalize(vec3(-ahead.z, 0.0, ahead.x));
    vec3 dir = normalize(ahead + side * at.x + cross(side, ahead) * at.y);
    float d = trace(eye, dir);
    if (d < 0.0) {
        gl_FragColor = vec4(0.2, 0.3, 0.45, 1.0);
        return;
    }
    float light = max(dot(slope(eye + dir * d), vec3(0.48, 0.8, 0.36)), 0.0);
    gl_FragColor = vec4(vec3(0.15 + 0.85 * light), 1.0);
}
