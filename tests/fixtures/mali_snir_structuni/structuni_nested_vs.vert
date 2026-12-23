attribute highp vec4 a_position;
varying mediump vec4 v_color;

struct U {
    highp float x;
    highp vec3 y;
};
struct T {
    highp vec4 p;
    U q;
    U r[2];
};
uniform T t;

void main()
{
    gl_Position = a_position + t.p;
    v_color = vec4(t.q.y, t.q.x) + vec4(t.r[1].y, t.r[0].x);
}
