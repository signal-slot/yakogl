varying mediump vec4 v_coords;

struct S {
    mediump float a;
    mediump vec3 b;
    int c;
    mediump vec2 d;
};
uniform S s;

void main()
{
    gl_FragColor = vec4(s.a, s.b.yz, float(s.c)) * v_coords + vec4(s.d, s.b.x, 1.0);
}
