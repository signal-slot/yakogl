attribute highp vec4 a_pos;
varying mediump vec4 v_c;
struct P { float a, b, c; };
struct Q { P x; float k; P y; };
void main()
{
    P p = P(a_pos.x, a_pos.y, a_pos.z);
    p.b = a_pos.w;
    Q q = Q(P(p.c, p.b, p.a), a_pos.w, P(p.a, p.b, p.c));
    v_c = vec4(q.x.a + q.y.a, q.x.b * q.y.b, q.x.c - q.y.c, q.k);
    gl_Position = a_pos;
}
