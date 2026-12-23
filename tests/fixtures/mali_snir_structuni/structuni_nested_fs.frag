varying mediump vec4 v_coords;

struct T {
    mediump float a;
    mediump vec2 b[2];
};
struct S {
    mediump float a;
    T b[3];
    int c;
};
uniform S s[2];

void main()
{
    mediump float r = (s[0].b[1].b[0].x + s[1].b[2].b[1].y) * s[0].b[0].a;
    mediump float g = s[1].b[0].b[0].y * s[0].b[2].a * s[1].b[2].a;
    mediump float b = s[0].b[2].b[1].y + s[0].b[1].b[0].y + s[1].a;
    mediump float a = float(s[0].c) + s[1].b[2].a - s[1].b[1].a;
    gl_FragColor = vec4(r, g, b, a) * v_coords;
}
