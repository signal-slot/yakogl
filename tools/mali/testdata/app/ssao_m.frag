precision mediump float;
varying vec3 v_p; varying vec3 v_n; varying vec2 v_uv;
uniform sampler2D where, facing;
uniform vec3 probe[12];
uniform mat4 lens;
uniform float reach;

/* a frame about n, turned by an angle that changes from pixel to pixel */
mat3 turned(vec3 n) {
    vec3 a = abs(n.z) < 0.9 ? vec3(0.0, 0.0, 1.0) : vec3(1.0, 0.0, 0.0);
    vec3 s = normalize(cross(a, n));
    vec3 t = cross(n, s);
    float angle = 6.2831853 * fract(dot(gl_FragCoord.xy, vec2(0.31, 0.47)));
    return mat3(s * cos(angle) + t * sin(angle), t * cos(angle) - s * sin(angle), n);
}

void main() {
    vec3 p = texture2D(where, v_uv).xyz;
    mat3 f = turned(normalize(texture2D(facing, v_uv).xyz));
    float shut = 0.0;
    for (int i = 0; i < 12; i++) {
        vec3 q = p + f * probe[i] * reach;
        vec4 c = lens * vec4(q, 1.0);
        float z = texture2D(where, 0.5 + 0.5 * c.xy / c.w).z;
        float gap = (z - q.z) / reach;
        if (gap > 0.0) shut += 1.0 / (1.0 + gap * gap);
    }
    gl_FragColor = vec4(vec3(1.0 - shut / 12.0), 1.0);
}
